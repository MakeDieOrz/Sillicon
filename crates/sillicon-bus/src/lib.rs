//! `sillicon-bus`: Single-Connection `quinn` QUIC Multiplexed Control Bus.
//!
//! Converges all non-media signaling onto one QUIC connection (`ALPN: sillicon-bus/v1`),
//! isolated across four strict priority tiers (`P0` ~ `P3`) to eliminate head-of-line blocking.

pub mod endpoint;
pub mod tcp_transport;

use std::sync::Arc;

use bytes::{BufMut, Bytes, BytesMut};
use serde::{Deserialize, Serialize};
use sillicon_wm::{FoldablePosture, MacWindowId, RectPt, SlotAssignment, ViewportMetrics};
use thiserror::Error;

use crate::endpoint::BusTelemetryCounters;
pub use crate::tcp_transport::{
    TCP_UPGRADE_ACK_MAGIC, TCP_UPGRADE_REQ_MAGIC, TcpControlBus, TcpDispatchGuard, TcpRole,
};

pub const SILLICON_BUS_ALPN: &[u8] = b"sillicon-bus/v1";
pub const WIRE_MAGIC: u8 = 0x53; // 'S'
pub const RAW_VIDEO_MAGIC: u8 = 0x56; // 'V'
pub const RAW_VIDEO_STREAM_MAGIC: u8 = 0x57; // 'W' continuous ordered video stream
pub const RAW_AUDIO_MAGIC: u8 = 0x41; // 'A'
pub const RAW_AUDIO_STREAM_MAGIC: u8 = 0x42; // 'B' continuous ordered audio stream
pub const WIRE_VERSION_V1: u8 = 0x01;
pub const WIRE_HEADER_LEN: usize = 8;
pub const RAW_VIDEO_HEADER_LEN: usize = 28;
pub const RAW_AUDIO_HEADER_LEN: usize = 20;

#[derive(Debug, Error)]
pub enum BusError {
    #[error("invalid wire header magic {0:#04x} (expected 0x53)")]
    InvalidMagic(u8),
    #[error("unsupported wire protocol version {0}")]
    UnsupportedVersion(u8),
    #[error("incomplete wire header or frame (len={0})")]
    IncompleteHeader(usize),
    #[error("serialization failure: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("QUIC connection error: {0}")]
    QuicConnection(#[from] quinn::ConnectionError),
    #[error("TLS configuration failure: {0}")]
    TlsConfig(&'static str),
    #[error("I/O failure: {0}")]
    Io(#[from] std::io::Error),
}

/// Four-tier priority classes mapped onto QUIC datagrams and weighted streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum PriorityClass {
    /// Highest realtime input: mouse/key (`Ctrl`↔`Cmd` per Bundle ID), touch, stylus, IME, 30Hz resize.
    P0RealtimeInput = 0,
    /// Window & viewport state: 4/8 UV slot table, overflow popups, `52pt` hit-rects, lazy menus, posture.
    P1WindowState = 1,
    /// System bridge: App catalog & icons, notifications, clipboard metadata, file associations.
    P2SystemBridge = 2,
    /// Bulk background: `DragEnter` pre-staging chunks, original clipboard image stream, FSKit/SMB I/O.
    P3BulkBackground = 3,
}

impl PriorityClass {
    pub const fn quinn_stream_weight(self) -> i32 {
        match self {
            Self::P0RealtimeInput => 255,
            Self::P1WindowState => 192,
            Self::P2SystemBridge => 96,
            Self::P3BulkBackground => 16,
        }
    }

    pub const fn from_two_bits(bits: u8) -> Self {
        match bits & 0b11 {
            0 => Self::P0RealtimeInput,
            1 => Self::P1WindowState,
            2 => Self::P2SystemBridge,
            _ => Self::P3BulkBackground,
        }
    }
}

bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct FrameFlags: u8 {
        const COMPRESSED_LZ4 = 0b00_0001;
        const REQUIRES_ACK   = 0b00_0010;
        const END_OF_BATCH   = 0b00_0100;
    }
}

/// 8-byte big-endian wire envelope header documented in `ARCHITECTURE.md` Section 4.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WireHeader {
    pub priority: PriorityClass,
    pub flags: FrameFlags,
    pub msg_type: u8,
    pub payload_len: u32,
}

impl WireHeader {
    pub fn encode(&self, dst: &mut BytesMut) {
        dst.reserve(WIRE_HEADER_LEN);
        dst.put_u8(WIRE_MAGIC);
        dst.put_u8(WIRE_VERSION_V1);
        let prio_flags = ((self.priority as u8) << 6) | (self.flags.bits() & 0x3F);
        dst.put_u8(prio_flags);
        dst.put_u8(self.msg_type);
        dst.put_u32(self.payload_len);
    }

    pub fn decode(src: &[u8]) -> Result<Self, BusError> {
        if src.len() < WIRE_HEADER_LEN {
            return Err(BusError::IncompleteHeader(src.len()));
        }
        if src[0] != WIRE_MAGIC {
            return Err(BusError::InvalidMagic(src[0]));
        }
        if src[1] != WIRE_VERSION_V1 {
            return Err(BusError::UnsupportedVersion(src[1]));
        }
        let prio_flags = src[2];
        let priority = PriorityClass::from_two_bits(prio_flags >> 6);
        let flags = FrameFlags::from_bits_truncate(prio_flags & 0x3F);
        let msg_type = src[3];
        let payload_len = u32::from_be_bytes([src[4], src[5], src[6], src[7]]);

        Ok(Self {
            priority,
            flags,
            msg_type,
            payload_len,
        })
    }
}

/// macOS 27 three-tier touch & stylus transport mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TouchCompatibilityTier {
    /// Tier 1: Optional `HIDDriverKit` digitizer (`0x0D/0x04`), waking native `36pt` macOS 27 targets.
    Tier1HidDigitizer,
    /// Tier 2: Driverless pixel-accurate `CGEvent` gesture synthesis (tap / scroll / 150ms drag / 400ms secondary).
    Tier2CgEventGestureSynth,
    /// Tier 3: Virtual trackpad relative cursor hover + stylus pressure/tilt passthrough.
    Tier3TrackpadHoverAndStylus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TouchContactPoint {
    pub contact_id: u32,
    pub x_norm: f32,
    pub y_norm: f32,
    pub pressure: f32,
    pub altitude_rad: Option<f32>,
    pub azimuth_rad: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseActionKind {
    Move,
    Down,
    Up,
    Scroll,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum P0InputMessage {
    PointerEvent {
        window_id: MacWindowId,
        x_pt: f32,
        y_pt: f32,
        buttons_mask: u8,
    },
    KeyEvent {
        window_id: MacWindowId,
        target_bundle_id: String,
        hid_usage_code: u16,
        pressed: bool,
        remap_ctrl_to_cmd: bool,
    },
    MultiTouchFrame {
        window_id: MacWindowId,
        tier: TouchCompatibilityTier,
        contacts: Vec<TouchContactPoint>,
    },
    ImeCaretSync {
        window_id: MacWindowId,
        caret_rect_pt: RectPt,
        preedit_text: Option<String>,
    },
    WindowResizeIntent30Hz {
        window_id: MacWindowId,
        requested_width_pt: f32,
        requested_height_pt: f32,
    },
    MouseAction {
        window_id: MacWindowId,
        kind: MouseActionKind,
        x_norm: f32,
        y_norm: f32,
        button: u8,
        delta_x: f32,
        delta_y: f32,
    },
    UnicodeTextInput {
        window_id: MacWindowId,
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InteractiveHitRect {
    pub rect_pt: RectPt,
    pub role_tag: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemoteWindowSummary {
    pub window_id: MacWindowId,
    pub title: String,
    pub bundle_id: String,
    pub width_pt: f32,
    pub height_pt: f32,
    pub slot_id: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum RemoteCursorKind {
    Arrow = 0,
    IBeam = 1,
    PointingHand = 2,
    Crosshair = 3,
    ResizeEW = 4,
    ResizeNS = 5,
    OpenHand = 6,
    ClosedHand = 7,
    NotAllowed = 8,
}

impl RemoteCursorKind {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::IBeam,
            2 => Self::PointingHand,
            3 => Self::Crosshair,
            4 => Self::ResizeEW,
            5 => Self::ResizeNS,
            6 => Self::OpenHand,
            7 => Self::ClosedHand,
            8 => Self::NotAllowed,
            _ => Self::Arrow,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum P1WindowMessage {
    SlotTableUpdate {
        slots: Vec<SlotAssignment>,
    },
    OverflowPopupDelta {
        popup_id: MacWindowId,
        parent_id: MacWindowId,
        frame_pt: RectPt,
        visible: bool,
    },
    TitlebarHitRectTable {
        window_id: MacWindowId,
        top_bar_height_pt: f32,
        interactive_rects: Vec<InteractiveHitRect>,
    },
    LazyGlobalMenuTreeJson {
        bundle_id: String,
        menu_json: String,
    },
    FoldablePostureSignal {
        posture: FoldablePosture,
        viewport: ViewportMetrics,
    },
    RemoteWindowCatalog {
        host_name: String,
        windows: Vec<RemoteWindowSummary>,
    },
    StreamWindowRequest {
        window_id: MacWindowId,
        width_px: u32,
        height_px: u32,
        fps: u32,
        prefer_hevc: bool,
        #[serde(default)]
        prefer_444: bool,
    },
    RefreshWindowCatalogRequest,
    LaunchRemoteAppRequest {
        app_name_or_bundle: String,
    },
    CloseRemoteWindowRequest {
        window_id: MacWindowId,
    },
    CursorShapeUpdate {
        window_id: MacWindowId,
        cursor_kind: RemoteCursorKind,
    },
    AudioStreamControl {
        enabled: bool,
        prefer_aac_eld: bool,
    },
    RequestLazyMenuBar {
        window_id: MacWindowId,
    },
    InvokeMenuBarItem {
        window_id: MacWindowId,
        path: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum P2BridgeMessage {
    AppCatalogSync {
        bundle_id: String,
        localized_name: String,
        png_icon_sha256: String,
    },
    SystemNotification {
        bundle_id: String,
        title: String,
        body: String,
    },
    ClipboardMetadata {
        sequence: u64,
        mime_types: Vec<String>,
        inline_utf8_text: Option<String>,
        promised_image_bytes: Option<u64>,
    },
    OpenAssociatedFileRequest {
        remote_virtual_path: String,
        preferred_bundle_id: Option<String>,
    },
    ClipboardImagePullRequest {
        sequence: u64,
    },
    FileTransferComplete {
        transfer_id: u64,
        relative_name: String,
        saved_path: String,
        total_bytes: u64,
    },
    AppIconResponse {
        bundle_id: String,
        width_px: u32,
        height_px: u32,
        #[serde(with = "serde_bytes_vec")]
        rgba_bytes: Vec<u8>,
    },
    AppIconRequest {
        bundle_id: String,
    },
    TouchDriverStatus {
        active_tier: TouchCompatibilityTier,
        driverkit_connected: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum P3BulkMessage {
    DragEnterFileChunk {
        transfer_id: u64,
        relative_name: String,
        offset: u64,
        eof: bool,
        #[serde(with = "serde_bytes_vec")]
        chunk: Vec<u8>,
    },
    ClipboardImagePullChunk {
        sequence: u64,
        offset: u64,
        eof: bool,
        #[serde(with = "serde_bytes_vec")]
        chunk: Vec<u8>,
    },
    VirtualSmbBlockIo {
        request_id: u64,
        inode: u64,
        offset: u64,
        length: u32,
    },
}

mod serde_bytes_vec {
    use core::fmt;

    use serde::de::{self, SeqAccess, Visitor};
    use serde::{Deserializer, Serializer};

    const B64_ALPHA: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b0 = u32::from(chunk[0]);
            let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
            let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
            let triple = (b0 << 16) | (b1 << 8) | b2;
            out.push(B64_ALPHA[((triple >> 18) & 0x3F) as usize] as char);
            out.push(B64_ALPHA[((triple >> 12) & 0x3F) as usize] as char);
            out.push(if chunk.len() > 1 {
                B64_ALPHA[((triple >> 6) & 0x3F) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                B64_ALPHA[(triple & 0x3F) as usize] as char
            } else {
                '='
            });
        }
        serializer.serialize_str(&out)
    }

    fn b64_val(b: u8) -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some(u32::from(b - b'A')),
            b'a'..=b'z' => Some(u32::from(b - b'a' + 26)),
            b'0'..=b'9' => Some(u32::from(b - b'0' + 52)),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        struct Base64OrByteSeqVisitor;

        impl<'de> Visitor<'de> for Base64OrByteSeqVisitor {
            type Value = Vec<u8>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a base64 string or byte sequence")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                let raw = v.as_bytes();
                if raw.is_empty() {
                    return Ok(Vec::new());
                }
                if raw.len() % 4 != 0 {
                    return Err(de::Error::custom("invalid base64 length"));
                }
                let mut out = Vec::with_capacity((raw.len() / 4) * 3);
                for quad in raw.chunks_exact(4) {
                    let v0 = b64_val(quad[0]).ok_or_else(|| de::Error::custom("bad base64"))?;
                    let v1 = b64_val(quad[1]).ok_or_else(|| de::Error::custom("bad base64"))?;
                    let pad2 = quad[2] == b'=';
                    let pad3 = quad[3] == b'=';
                    let v2 = if pad2 {
                        0
                    } else {
                        b64_val(quad[2]).ok_or_else(|| de::Error::custom("bad base64"))?
                    };
                    let v3 = if pad3 {
                        0
                    } else {
                        b64_val(quad[3]).ok_or_else(|| de::Error::custom("bad base64"))?
                    };
                    let triple = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
                    out.push(((triple >> 16) & 0xFF) as u8);
                    if !pad2 {
                        out.push(((triple >> 8) & 0xFF) as u8);
                    }
                    if !pad3 {
                        out.push((triple & 0xFF) as u8);
                    }
                }
                Ok(out)
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = Vec::with_capacity(seq.size_hint().unwrap_or(0));
                while let Some(b) = seq.next_element::<u8>()? {
                    out.push(b);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_any(Base64OrByteSeqVisitor)
    }
}

/// Unified typed message hierarchy across all four QUIC priority tiers (`P0` ~ `P3`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ControlMessage {
    P0(P0InputMessage),
    P1(P1WindowMessage),
    P2(P2BridgeMessage),
    P3(P3BulkMessage),
}

impl ControlMessage {
    pub const fn priority(&self) -> PriorityClass {
        match self {
            Self::P0(_) => PriorityClass::P0RealtimeInput,
            Self::P1(_) => PriorityClass::P1WindowState,
            Self::P2(_) => PriorityClass::P2SystemBridge,
            Self::P3(_) => PriorityClass::P3BulkBackground,
        }
    }

    pub const fn msg_type(&self) -> u8 {
        match self {
            Self::P0(P0InputMessage::PointerEvent { .. }) => 0x01,
            Self::P0(P0InputMessage::KeyEvent { .. }) => 0x02,
            Self::P0(P0InputMessage::MultiTouchFrame { .. }) => 0x03,
            Self::P0(P0InputMessage::ImeCaretSync { .. }) => 0x05,
            Self::P0(P0InputMessage::WindowResizeIntent30Hz { .. }) => 0x06,
            Self::P0(P0InputMessage::MouseAction { .. }) => 0x07,
            Self::P0(P0InputMessage::UnicodeTextInput { .. }) => 0x08,
            Self::P1(P1WindowMessage::SlotTableUpdate { .. }) => 0x40,
            Self::P1(P1WindowMessage::OverflowPopupDelta { .. }) => 0x41,
            Self::P1(P1WindowMessage::TitlebarHitRectTable { .. }) => 0x42,
            Self::P1(P1WindowMessage::LazyGlobalMenuTreeJson { .. }) => 0x43,
            Self::P1(P1WindowMessage::FoldablePostureSignal { .. }) => 0x44,
            Self::P1(P1WindowMessage::RemoteWindowCatalog { .. }) => 0x45,
            Self::P1(P1WindowMessage::StreamWindowRequest { .. }) => 0x46,
            Self::P1(P1WindowMessage::RefreshWindowCatalogRequest) => 0x47,
            Self::P1(P1WindowMessage::LaunchRemoteAppRequest { .. }) => 0x48,
            Self::P1(P1WindowMessage::CloseRemoteWindowRequest { .. }) => 0x49,
            Self::P1(P1WindowMessage::CursorShapeUpdate { .. }) => 0x4A,
            Self::P1(P1WindowMessage::AudioStreamControl { .. }) => 0x4B,
            Self::P1(P1WindowMessage::RequestLazyMenuBar { .. }) => 0x4C,
            Self::P1(P1WindowMessage::InvokeMenuBarItem { .. }) => 0x4D,
            Self::P2(P2BridgeMessage::AppCatalogSync { .. }) => 0x80,
            Self::P2(P2BridgeMessage::SystemNotification { .. }) => 0x81,
            Self::P2(P2BridgeMessage::ClipboardMetadata { .. }) => 0x82,
            Self::P2(P2BridgeMessage::OpenAssociatedFileRequest { .. }) => 0x83,
            Self::P2(P2BridgeMessage::ClipboardImagePullRequest { .. }) => 0x84,
            Self::P2(P2BridgeMessage::FileTransferComplete { .. }) => 0x85,
            Self::P2(P2BridgeMessage::AppIconResponse { .. }) => 0x86,
            Self::P2(P2BridgeMessage::AppIconRequest { .. }) => 0x87,
            Self::P2(P2BridgeMessage::TouchDriverStatus { .. }) => 0x88,
            Self::P3(P3BulkMessage::DragEnterFileChunk { .. }) => 0xC0,
            Self::P3(P3BulkMessage::ClipboardImagePullChunk { .. }) => 0xC1,
            Self::P3(P3BulkMessage::VirtualSmbBlockIo { .. }) => 0xC2,
        }
    }

    pub fn encode_frame(&self, flags: FrameFlags) -> Result<Bytes, BusError> {
        let payload = serde_json::to_vec(self)?;
        let header = WireHeader {
            priority: self.priority(),
            flags,
            msg_type: self.msg_type(),
            payload_len: payload.len() as u32,
        };
        let mut buf = BytesMut::with_capacity(WIRE_HEADER_LEN + payload.len());
        header.encode(&mut buf);
        buf.extend_from_slice(&payload);
        Ok(buf.freeze())
    }
}

/// Binary Annex-B video access unit framed with `RAW_VIDEO_MAGIC` (`0x56`) over QUIC uni-streams.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawVideoFrame {
    pub window_id: MacWindowId,
    pub pts_us: u64,
    pub is_keyframe: bool,
    pub is_hevc: bool,
    pub is_444: bool,
    pub width_px: u32,
    pub height_px: u32,
    pub annexb: Bytes,
}

impl RawVideoFrame {
    pub fn encode(&self) -> Bytes {
        let mut buf = BytesMut::with_capacity(RAW_VIDEO_HEADER_LEN + self.annexb.len());
        buf.put_u8(RAW_VIDEO_MAGIC);
        buf.put_u8(WIRE_VERSION_V1);
        let flags = u8::from(self.is_keyframe)
            | (u8::from(self.is_hevc) << 1)
            | (u8::from(self.is_444) << 2);
        buf.put_u8(flags);
        buf.put_u8(0);
        buf.put_u64(self.window_id);
        buf.put_u64(self.pts_us);
        buf.put_u32(self.width_px);
        buf.put_u32(self.height_px);
        buf.extend_from_slice(&self.annexb);
        buf.freeze()
    }

    pub fn decode(bytes: Bytes) -> Result<Self, BusError> {
        if bytes.len() < RAW_VIDEO_HEADER_LEN {
            return Err(BusError::IncompleteHeader(bytes.len()));
        }
        if bytes[0] != RAW_VIDEO_MAGIC {
            return Err(BusError::InvalidMagic(bytes[0]));
        }
        if bytes[1] != WIRE_VERSION_V1 {
            return Err(BusError::UnsupportedVersion(bytes[1]));
        }
        let flags = bytes[2];
        let is_keyframe = (flags & 0b001) != 0;
        let is_hevc = (flags & 0b010) != 0;
        let is_444 = (flags & 0b100) != 0;
        let window_id = u64::from_be_bytes([
            bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9], bytes[10], bytes[11],
        ]);
        let pts_us = u64::from_be_bytes([
            bytes[12], bytes[13], bytes[14], bytes[15], bytes[16], bytes[17], bytes[18], bytes[19],
        ]);
        let width_px = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        let height_px = u32::from_be_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
        let annexb = bytes.slice(RAW_VIDEO_HEADER_LEN..);
        Ok(Self {
            window_id,
            pts_us,
            is_keyframe,
            is_hevc,
            is_444,
            width_px,
            height_px,
            annexb,
        })
    }
}

/// Wire audio payload codec identifier inside [`RawAudioFrame`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum AudioCodecKind {
    PcmInt16Le = 0,
    AacEldSbr = 1,
}

impl AudioCodecKind {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::AacEldSbr,
            _ => Self::PcmInt16Le,
        }
    }
}

/// Binary realtime audio packet framed with `RAW_AUDIO_MAGIC` (`0x41`) over QUIC uni-streams.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawAudioFrame {
    pub pts_us: u64,
    pub codec: AudioCodecKind,
    pub channels: u8,
    pub sample_rate_hz: u32,
    pub magic_cookie: Bytes,
    pub payload: Bytes,
}

impl RawAudioFrame {
    pub fn encode(&self) -> Bytes {
        let cookie_len = self.magic_cookie.len().min(u16::MAX as usize);
        let mut buf =
            BytesMut::with_capacity(RAW_AUDIO_HEADER_LEN + cookie_len + self.payload.len());
        buf.put_u8(RAW_AUDIO_MAGIC);
        buf.put_u8(WIRE_VERSION_V1);
        buf.put_u8(self.codec as u8);
        buf.put_u8(self.channels);
        buf.put_u32(self.sample_rate_hz);
        buf.put_u64(self.pts_us);
        buf.put_u16(cookie_len as u16);
        buf.put_u16(0);
        buf.extend_from_slice(&self.magic_cookie[..cookie_len]);
        buf.extend_from_slice(&self.payload);
        buf.freeze()
    }

    pub fn decode(bytes: Bytes) -> Result<Self, BusError> {
        if bytes.len() < RAW_AUDIO_HEADER_LEN {
            return Err(BusError::IncompleteHeader(bytes.len()));
        }
        if bytes[0] != RAW_AUDIO_MAGIC {
            return Err(BusError::InvalidMagic(bytes[0]));
        }
        if bytes[1] != WIRE_VERSION_V1 {
            return Err(BusError::UnsupportedVersion(bytes[1]));
        }
        let codec = AudioCodecKind::from_u8(bytes[2]);
        let channels = bytes[3];
        let sample_rate_hz = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        let pts_us = u64::from_be_bytes([
            bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15],
        ]);
        let cookie_len = u16::from_be_bytes([bytes[16], bytes[17]]) as usize;
        let cookie_end = RAW_AUDIO_HEADER_LEN + cookie_len;
        if bytes.len() < cookie_end {
            return Err(BusError::IncompleteHeader(bytes.len()));
        }
        let magic_cookie = bytes.slice(RAW_AUDIO_HEADER_LEN..cookie_end);
        let payload = bytes.slice(cookie_end..);
        Ok(Self {
            pts_us,
            codec,
            channels,
            sample_rate_hz,
            magic_cookie,
            payload,
        })
    }
}

/// Multiplexed `quinn::Connection` handle routing messages with QUIC stream priority weights
/// and persistent FIFO streams for reliable `P0` input events, `RawVideoFrame`, and `RawAudioFrame` streams.
#[derive(Debug, Clone)]
pub struct QuinnControlBus {
    connection: quinn::Connection,
    telemetry: Arc<BusTelemetryCounters>,
    p0_stream: Arc<tokio::sync::Mutex<Option<quinn::SendStream>>>,
    video_stream: Arc<tokio::sync::Mutex<Option<quinn::SendStream>>>,
    audio_stream: Arc<tokio::sync::Mutex<Option<quinn::SendStream>>>,
}

impl QuinnControlBus {
    pub fn new(connection: quinn::Connection) -> Self {
        Self {
            connection,
            telemetry: Arc::new(BusTelemetryCounters::default()),
            p0_stream: Arc::new(tokio::sync::Mutex::new(None)),
            video_stream: Arc::new(tokio::sync::Mutex::new(None)),
            audio_stream: Arc::new(tokio::sync::Mutex::new(None)),
        }
    }

    pub fn with_telemetry(
        connection: quinn::Connection,
        telemetry: Arc<BusTelemetryCounters>,
    ) -> Self {
        Self {
            connection,
            telemetry,
            p0_stream: Arc::new(tokio::sync::Mutex::new(None)),
            video_stream: Arc::new(tokio::sync::Mutex::new(None)),
            audio_stream: Arc::new(tokio::sync::Mutex::new(None)),
        }
    }

    pub fn connection(&self) -> &quinn::Connection {
        &self.connection
    }

    pub fn telemetry(&self) -> &Arc<BusTelemetryCounters> {
        &self.telemetry
    }

    pub async fn send(&self, msg: &ControlMessage) -> Result<(), BusError> {
        let frame = msg.encode_frame(FrameFlags::empty())?;
        let prio = msg.priority();

        // Only hover pointer moves use unreliable datagrams; clicks, drags, keys, and IME use FIFO streams.
        let is_hover_move = matches!(
            msg,
            ControlMessage::P0(P0InputMessage::PointerEvent { buttons_mask: 0, .. })
                | ControlMessage::P0(P0InputMessage::MouseAction {
                    kind: MouseActionKind::Move,
                    button: 0,
                    ..
                })
        );
        if is_hover_move
            && self
                .connection
                .max_datagram_size()
                .is_some_and(|mtu| frame.len() <= mtu)
            && self.connection.send_datagram(frame.clone()).is_ok()
        {
            self.telemetry.record_tx(prio, frame.len(), true);
            return Ok(());
        }

        if prio == PriorityClass::P0RealtimeInput {
            let mut guard = self.p0_stream.lock().await;
            if guard.is_none() {
                let s = self.connection.open_uni().await?;
                let _ = s.set_priority(prio.quinn_stream_weight());
                *guard = Some(s);
            }
            if let Some(stream) = guard.as_mut() {
                if let Err(e) = stream.write_all(&frame).await {
                    *guard = None;
                    return Err(BusError::Io(std::io::Error::new(
                        std::io::ErrorKind::BrokenPipe,
                        e.to_string(),
                    )));
                }
                self.telemetry.record_tx(prio, frame.len(), false);
                return Ok(());
            }
        }

        let mut stream = self.connection.open_uni().await?;
        let _ = stream.set_priority(prio.quinn_stream_weight());
        stream.write_all(&frame).await.map_err(|e| {
            BusError::Io(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                e.to_string(),
            ))
        })?;
        let _ = stream.finish();
        self.telemetry.record_tx(prio, frame.len(), false);
        Ok(())
    }

    pub async fn send_video_frame(&self, frame: &RawVideoFrame) -> Result<(), BusError> {
        let encoded = frame.encode();
        let len_prefix = u32::try_from(encoded.len())
            .map_err(|_| BusError::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, "frame too large")))?
            .to_be_bytes();

        let mut guard = self.video_stream.lock().await;
        if guard.is_none() {
            let mut s = self.connection.open_uni().await?;
            let _ = s.set_priority(160);
            if let Err(e) = s.write_all(&[RAW_VIDEO_STREAM_MAGIC]).await {
                return Err(BusError::Io(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    e.to_string(),
                )));
            }
            *guard = Some(s);
        }
        if let Some(stream) = guard.as_mut() {
            if let Err(e) = stream.write_all(&len_prefix).await {
                *guard = None;
                return Err(BusError::Io(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    e.to_string(),
                )));
            }
            if let Err(e) = stream.write_all(&encoded).await {
                *guard = None;
                return Err(BusError::Io(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    e.to_string(),
                )));
            }
        }
        self.telemetry
            .record_tx(PriorityClass::P1WindowState, encoded.len(), false);
        Ok(())
    }

    pub async fn send_audio_frame(&self, frame: &RawAudioFrame) -> Result<(), BusError> {
        let encoded = frame.encode();
        let len_prefix = u32::try_from(encoded.len())
            .map_err(|_| {
                BusError::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "audio frame too large",
                ))
            })?
            .to_be_bytes();

        let mut guard = self.audio_stream.lock().await;
        if guard.is_none() {
            let mut s = self.connection.open_uni().await?;
            let _ = s.set_priority(220);
            if let Err(e) = s.write_all(&[RAW_AUDIO_STREAM_MAGIC]).await {
                return Err(BusError::Io(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    e.to_string(),
                )));
            }
            *guard = Some(s);
        }
        if let Some(stream) = guard.as_mut() {
            if let Err(e) = stream.write_all(&len_prefix).await {
                *guard = None;
                return Err(BusError::Io(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    e.to_string(),
                )));
            }
            if let Err(e) = stream.write_all(&encoded).await {
                *guard = None;
                return Err(BusError::Io(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    e.to_string(),
                )));
            }
        }
        self.telemetry
            .record_tx(PriorityClass::P1WindowState, encoded.len(), false);
        Ok(())
    }
}

/// Transport-agnostic active session bus (primary `quinn` QUIC or optional AEAD TCP fallback).
#[derive(Debug, Clone)]
pub enum SessionBus {
    Quic(QuinnControlBus),
    Tcp(TcpControlBus),
}

impl SessionBus {
    pub fn is_tcp_fallback(&self) -> bool {
        matches!(self, Self::Tcp(_))
    }

    pub fn telemetry(&self) -> &Arc<BusTelemetryCounters> {
        match self {
            Self::Quic(q) => q.telemetry(),
            Self::Tcp(t) => t.telemetry(),
        }
    }

    pub fn rtt_ms(&self) -> f32 {
        match self {
            Self::Quic(q) => q.connection().rtt().as_secs_f32() * 1000.0,
            Self::Tcp(t) => t.rtt_ms(),
        }
    }

    pub async fn send(&self, msg: &ControlMessage) -> Result<(), BusError> {
        match self {
            Self::Quic(q) => q.send(msg).await,
            Self::Tcp(t) => t.send(msg).await,
        }
    }

    pub async fn send_video_frame(&self, frame: &RawVideoFrame) -> Result<(), BusError> {
        match self {
            Self::Quic(q) => q.send_video_frame(frame).await,
            Self::Tcp(t) => t.send_video_frame(frame).await,
        }
    }

    pub async fn send_audio_frame(&self, frame: &RawAudioFrame) -> Result<(), BusError> {
        match self {
            Self::Quic(q) => q.send_audio_frame(frame).await,
            Self::Tcp(t) => t.send_audio_frame(frame).await,
        }
    }

    pub async fn send_keepalive_ping(&self) -> Result<(), BusError> {
        match self {
            Self::Quic(_) => Ok(()),
            Self::Tcp(t) => t.send_keepalive_ping().await,
        }
    }

    pub async fn closed(&self) {
        match self {
            Self::Quic(q) => {
                let _ = q.connection().closed().await;
            }
            Self::Tcp(_) => std::future::pending().await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::endpoint::{
        build_server_endpoint, connect_client_bus, spawn_incoming_dispatch,
        spawn_incoming_dispatch_with_video,
    };

    #[test]
    fn wire_header_roundtrip_preserves_priority_and_flags() {
        let orig = WireHeader {
            priority: PriorityClass::P1WindowState,
            flags: FrameFlags::REQUIRES_ACK | FrameFlags::END_OF_BATCH,
            msg_type: 0x42,
            payload_len: 1024,
        };
        let mut buf = BytesMut::new();
        orig.encode(&mut buf);
        assert_eq!(buf.len(), WIRE_HEADER_LEN);

        let decoded = WireHeader::decode(&buf).unwrap();
        assert_eq!(decoded, orig);
        assert_eq!(decoded.priority.quinn_stream_weight(), 192);
    }

    #[test]
    fn control_message_encodes_with_matching_opcode() {
        let msg = ControlMessage::P0(P0InputMessage::WindowResizeIntent30Hz {
            window_id: 42,
            requested_width_pt: 1280.0,
            requested_height_pt: 800.0,
        });
        let frame = msg.encode_frame(FrameFlags::empty()).unwrap();
        let hdr = WireHeader::decode(&frame).unwrap();
        assert_eq!(hdr.priority, PriorityClass::P0RealtimeInput);
        assert_eq!(hdr.msg_type, 0x06);
        assert_eq!(frame.len(), WIRE_HEADER_LEN + hdr.payload_len as usize);
    }

    #[tokio::test]
    async fn quic_loopback_multiplexes_p0_through_p3_without_hol() {
        let (srv_ep, cert_der) =
            build_server_endpoint("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr = srv_ep.local_addr().unwrap();

        let srv_handle = tokio::spawn(async move {
            let incoming = srv_ep.accept().await.unwrap();
            let conn = incoming.await.unwrap();
            let tel = Arc::new(BusTelemetryCounters::default());
            let mut rx = spawn_incoming_dispatch(conn, tel.clone());
            let mut received = Vec::new();
            while let Some(msg) = rx.recv().await {
                received.push(msg);
                if received.len() == 3 {
                    break;
                }
            }
            (received, tel.snapshot())
        });

        let (_cli_ep, cli_conn) = connect_client_bus(addr, Some(cert_der)).await.unwrap();
        let bus = QuinnControlBus::new(cli_conn);

        bus.send(&ControlMessage::P0(P0InputMessage::PointerEvent {
            window_id: 1,
            x_pt: 120.0,
            y_pt: 44.0,
            buttons_mask: 1,
        }))
        .await
        .unwrap();
        bus.send(&ControlMessage::P1(P1WindowMessage::TitlebarHitRectTable {
            window_id: 1,
            top_bar_height_pt: 52.0,
            interactive_rects: vec![],
        }))
        .await
        .unwrap();
        bus.send(&ControlMessage::P2(P2BridgeMessage::SystemNotification {
            bundle_id: "com.apple.Terminal".into(),
            title: "Build Done".into(),
            body: "0 warnings".into(),
        }))
        .await
        .unwrap();

        let (received, snap) = srv_handle.await.unwrap();
        assert_eq!(received.len(), 3);
        assert_eq!(snap.p0_packets + snap.p1_packets + snap.p2_packets, 3);
    }

    #[tokio::test]
    async fn raw_video_frame_roundtrip_and_quic_loopback() {
        let sample = RawVideoFrame {
            window_id: 77,
            pts_us: 123_456_789,
            is_keyframe: true,
            is_hevc: false,
            is_444: false,
            width_px: 1280,
            height_px: 720,
            annexb: Bytes::from_static(&[0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0x00, 0x1E]),
        };
        let decoded = RawVideoFrame::decode(sample.encode()).unwrap();
        assert_eq!(decoded, sample);

        let (srv_ep, cert_der) =
            build_server_endpoint("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr = srv_ep.local_addr().unwrap();

        let srv_handle = tokio::spawn(async move {
            let incoming = srv_ep.accept().await.unwrap();
            let conn = incoming.await.unwrap();
            let tel = Arc::new(BusTelemetryCounters::default());
            let (_ctrl_rx, mut video_rx) = spawn_incoming_dispatch_with_video(conn, tel);
            video_rx.recv().await.unwrap()
        });

        let (_cli_ep, cli_conn) = connect_client_bus(addr, Some(cert_der)).await.unwrap();
        let bus = QuinnControlBus::new(cli_conn);
        bus.send_video_frame(&sample).await.unwrap();

        let got = srv_handle.await.unwrap();
        assert_eq!(got, sample);
    }

    #[tokio::test]
    async fn p0_ordered_stream_preserves_click_and_key_fifo_order() {
        let (srv_ep, cert_der) =
            build_server_endpoint("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr = srv_ep.local_addr().unwrap();

        let srv_handle = tokio::spawn(async move {
            let incoming = srv_ep.accept().await.unwrap();
            let conn = incoming.await.unwrap();
            let tel = Arc::new(BusTelemetryCounters::default());
            let mut rx = spawn_incoming_dispatch(conn, tel);
            let mut order = Vec::new();
            while let Some(msg) = rx.recv().await {
                order.push(msg);
                if order.len() == 40 {
                    break;
                }
            }
            order
        });

        let (_cli_ep, cli_conn) = connect_client_bus(addr, Some(cert_der)).await.unwrap();
        let bus = QuinnControlBus::new(cli_conn);
        let mut expected = Vec::with_capacity(40);
        for i in 0..10u16 {
            let seq_msgs = [
                ControlMessage::P0(P0InputMessage::MouseAction {
                    window_id: 99,
                    kind: MouseActionKind::Down,
                    x_norm: 0.1 + f32::from(i) * 0.01,
                    y_norm: 0.2,
                    button: 1,
                    delta_x: 0.0,
                    delta_y: 0.0,
                }),
                ControlMessage::P0(P0InputMessage::MouseAction {
                    window_id: 99,
                    kind: MouseActionKind::Up,
                    x_norm: 0.1 + f32::from(i) * 0.01,
                    y_norm: 0.2,
                    button: 1,
                    delta_x: 0.0,
                    delta_y: 0.0,
                }),
                ControlMessage::P0(P0InputMessage::KeyEvent {
                    window_id: 99,
                    target_bundle_id: "com.apple.Finder".into(),
                    hid_usage_code: 0x04 + i,
                    pressed: true,
                    remap_ctrl_to_cmd: true,
                }),
                ControlMessage::P0(P0InputMessage::KeyEvent {
                    window_id: 99,
                    target_bundle_id: "com.apple.Finder".into(),
                    hid_usage_code: 0x04 + i,
                    pressed: false,
                    remap_ctrl_to_cmd: true,
                }),
            ];
            for m in seq_msgs {
                bus.send(&m).await.unwrap();
                expected.push(m);
            }
        }

        let got = srv_handle.await.unwrap();
        assert_eq!(got, expected);
    }

    #[tokio::test]
    async fn ordered_video_stream_preserves_frame_pts_order() {
        let (srv_ep, cert_der) =
            build_server_endpoint("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr = srv_ep.local_addr().unwrap();

        let srv_handle = tokio::spawn(async move {
            let incoming = srv_ep.accept().await.unwrap();
            let conn = incoming.await.unwrap();
            let tel = Arc::new(BusTelemetryCounters::default());
            let (_ctrl_rx, mut video_rx) = spawn_incoming_dispatch_with_video(conn, tel);
            let mut pts = Vec::new();
            while let Some(vf) = video_rx.recv().await {
                pts.push(vf.pts_us);
                if pts.len() == 25 {
                    break;
                }
            }
            pts
        });

        let (_cli_ep, cli_conn) = connect_client_bus(addr, Some(cert_der)).await.unwrap();
        let bus = QuinnControlBus::new(cli_conn);
        let mut expected = Vec::new();
        for idx in 1..=25u64 {
            let pts_us = idx * 16_667;
            expected.push(pts_us);
            bus.send_video_frame(&RawVideoFrame {
                window_id: 77,
                pts_us,
                is_keyframe: idx == 1,
                is_hevc: false,
                is_444: false,
                width_px: 1280,
                height_px: 720,
                annexb: Bytes::from(vec![0, 0, 0, 1, 0x65, idx as u8]),
            })
            .await
            .unwrap();
        }

        let got = srv_handle.await.unwrap();
        assert_eq!(got, expected);
    }

    #[test]
    fn phase1_cursor_launch_close_and_hevc_444_roundtrip() {
        assert_eq!(RemoteCursorKind::from_u8(1), RemoteCursorKind::IBeam);
        assert_eq!(RemoteCursorKind::from_u8(8), RemoteCursorKind::NotAllowed);
        assert_eq!(RemoteCursorKind::from_u8(99), RemoteCursorKind::Arrow);

        let m_launch = ControlMessage::P1(P1WindowMessage::LaunchRemoteAppRequest {
            app_name_or_bundle: "com.apple.TextEdit".into(),
        });
        assert_eq!(
            WireHeader::decode(&m_launch.encode_frame(FrameFlags::empty()).unwrap())
                .unwrap()
                .msg_type,
            0x48
        );

        let m_close = ControlMessage::P1(P1WindowMessage::CloseRemoteWindowRequest { window_id: 9 });
        assert_eq!(
            WireHeader::decode(&m_close.encode_frame(FrameFlags::empty()).unwrap())
                .unwrap()
                .msg_type,
            0x49
        );

        let m_cursor = ControlMessage::P1(P1WindowMessage::CursorShapeUpdate {
            window_id: 9,
            cursor_kind: RemoteCursorKind::PointingHand,
        });
        assert_eq!(
            WireHeader::decode(&m_cursor.encode_frame(FrameFlags::empty()).unwrap())
                .unwrap()
                .msg_type,
            0x4A
        );

        let vf = RawVideoFrame {
            window_id: 55,
            pts_us: 999,
            is_keyframe: true,
            is_hevc: true,
            is_444: true,
            width_px: 1920,
            height_px: 1080,
            annexb: Bytes::from_static(&[0x00, 0x00, 0x00, 0x01, 0x40, 0x01]),
        };
        let dec = RawVideoFrame::decode(vf.encode()).unwrap();
        assert!(dec.is_keyframe && dec.is_hevc && dec.is_444);
        assert_eq!(dec, vf);
    }

    #[tokio::test]
    async fn phase2_audio_stream_clipboard_icon_and_base64_roundtrip() {
        assert_eq!(AudioCodecKind::from_u8(1), AudioCodecKind::AacEldSbr);
        assert_eq!(AudioCodecKind::from_u8(99), AudioCodecKind::PcmInt16Le);

        let msgs = [
            (
                ControlMessage::P1(P1WindowMessage::AudioStreamControl {
                    enabled: true,
                    prefer_aac_eld: true,
                }),
                0x4B,
            ),
            (
                ControlMessage::P2(P2BridgeMessage::ClipboardImagePullRequest { sequence: 12 }),
                0x84,
            ),
            (
                ControlMessage::P2(P2BridgeMessage::FileTransferComplete {
                    transfer_id: 7,
                    relative_name: "demo.png".into(),
                    saved_path: "/tmp/demo.png".into(),
                    total_bytes: 512,
                }),
                0x85,
            ),
            (
                ControlMessage::P2(P2BridgeMessage::AppIconResponse {
                    bundle_id: "com.apple.finder".into(),
                    width_px: 2,
                    height_px: 2,
                    rgba_bytes: vec![1, 2, 3, 255, 4, 5, 6, 255],
                }),
                0x86,
            ),
            (
                ControlMessage::P2(P2BridgeMessage::AppIconRequest {
                    bundle_id: "com.apple.finder".into(),
                }),
                0x87,
            ),
        ];
        for (m, opcode) in msgs {
            let enc = m.encode_frame(FrameFlags::empty()).unwrap();
            let hdr = WireHeader::decode(&enc).unwrap();
            assert_eq!(hdr.msg_type, opcode);
            let dec = crate::endpoint::decode_control_frame(&enc).unwrap();
            assert_eq!(dec, m);
        }

        let drag = ControlMessage::P3(P3BulkMessage::DragEnterFileChunk {
            transfer_id: 99,
            relative_name: "shot.png".into(),
            offset: 0,
            eof: true,
            chunk: vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A],
        });
        let drag_enc = drag.encode_frame(FrameFlags::empty()).unwrap();
        let drag_json = std::str::from_utf8(&drag_enc[WIRE_HEADER_LEN..]).unwrap();
        assert!(drag_json.contains("\"iVBORw0KGgo=\""));
        assert_eq!(
            crate::endpoint::decode_control_frame(&drag_enc).unwrap(),
            drag
        );

        let sample_audio = RawAudioFrame {
            pts_us: 48_000,
            codec: AudioCodecKind::AacEldSbr,
            channels: 2,
            sample_rate_hz: 48_000,
            magic_cookie: Bytes::from_static(&[0xF8, 0xE8, 0x50, 0x00]),
            payload: Bytes::from_static(&[0x11, 0x22, 0x33, 0x44]),
        };
        assert_eq!(
            RawAudioFrame::decode(sample_audio.encode()).unwrap(),
            sample_audio
        );

        let (srv_ep, cert_der) =
            build_server_endpoint("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr = srv_ep.local_addr().unwrap();
        let srv_handle = tokio::spawn(async move {
            let incoming = srv_ep.accept().await.unwrap();
            let conn = incoming.await.unwrap();
            let tel = Arc::new(BusTelemetryCounters::default());
            let (_ctrl_rx, _video_rx, mut audio_rx) =
                crate::endpoint::spawn_incoming_dispatch_with_media(conn, tel);
            audio_rx.recv().await.unwrap()
        });

        let (_cli_ep, cli_conn) = connect_client_bus(addr, Some(cert_der)).await.unwrap();
        let bus = QuinnControlBus::new(cli_conn);
        bus.send_audio_frame(&sample_audio).await.unwrap();

        let got = srv_handle.await.unwrap();
        assert_eq!(got, sample_audio);
    }

    #[tokio::test]
    async fn phase3_menu_bar_touch_status_and_ime_roundtrip() {
        let messages = vec![
            (
                ControlMessage::P1(P1WindowMessage::RequestLazyMenuBar { window_id: 2048 }),
                0x4C,
            ),
            (
                ControlMessage::P1(P1WindowMessage::InvokeMenuBarItem {
                    window_id: 2048,
                    path: vec!["File".into(), "New Window".into()],
                }),
                0x4D,
            ),
            (
                ControlMessage::P1(P1WindowMessage::LazyGlobalMenuTreeJson {
                    bundle_id: "com.apple.finder".into(),
                    menu_json: r#"[{"title":"File","enabled":true,"shortcut":"⌘N","children":[]}]"#
                        .into(),
                }),
                0x43,
            ),
            (
                ControlMessage::P2(P2BridgeMessage::TouchDriverStatus {
                    active_tier: TouchCompatibilityTier::Tier1HidDigitizer,
                    driverkit_connected: true,
                }),
                0x88,
            ),
            (
                ControlMessage::P0(P0InputMessage::MultiTouchFrame {
                    window_id: 2048,
                    tier: TouchCompatibilityTier::Tier1HidDigitizer,
                    contacts: vec![TouchContactPoint {
                        contact_id: 1,
                        x_norm: 0.25,
                        y_norm: 0.75,
                        pressure: 0.5,
                        altitude_rad: Some(1.2),
                        azimuth_rad: Some(0.4),
                    }],
                }),
                0x03,
            ),
            (
                ControlMessage::P0(P0InputMessage::ImeCaretSync {
                    window_id: 2048,
                    caret_rect_pt: RectPt {
                        x: 0.42,
                        y: 0.31,
                        width: 0.01,
                        height: 0.03,
                    },
                    preedit_text: None,
                }),
                0x05,
            ),
            (
                ControlMessage::P1(P1WindowMessage::TitlebarHitRectTable {
                    window_id: 2048,
                    top_bar_height_pt: 52.0,
                    interactive_rects: vec![InteractiveHitRect {
                        rect_pt: RectPt {
                            x: 14.0,
                            y: 12.0,
                            width: 62.0,
                            height: 24.0,
                        },
                        role_tag: "AXCloseZoomMinimizeCluster".into(),
                    }],
                }),
                0x42,
            ),
        ];

        for (msg, expected_opcode) in &messages {
            let encoded = msg.encode_frame(FrameFlags::empty()).unwrap();
            let hdr = WireHeader::decode(&encoded).unwrap();
            assert_eq!(hdr.msg_type, *expected_opcode);
            let decoded = crate::endpoint::decode_control_frame(&encoded).unwrap();
            assert_eq!(&decoded, msg);
        }

        let (srv_ep, cert_der) =
            build_server_endpoint("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr = srv_ep.local_addr().unwrap();
        let expected_count = messages.len();
        let srv_handle = tokio::spawn(async move {
            let incoming = srv_ep.accept().await.unwrap();
            let conn = incoming.await.unwrap();
            let tel = Arc::new(BusTelemetryCounters::default());
            let mut rx = crate::endpoint::spawn_incoming_dispatch(conn, tel);
            let mut out = Vec::with_capacity(expected_count);
            for _ in 0..expected_count {
                out.push(rx.recv().await.unwrap());
            }
            out
        });

        let (_cli_ep, cli_conn) = connect_client_bus(addr, Some(cert_der)).await.unwrap();
        let bus = QuinnControlBus::new(cli_conn);
        for (msg, _) in &messages {
            bus.send(msg).await.unwrap();
        }
        let mut received = srv_handle.await.unwrap();
        // QUIC per-priority streams may interleave across P0/P1/P2, so verify membership cleanly.
        assert_eq!(received.len(), messages.len());
        for (msg, _) in &messages {
            let pos = received.iter().position(|r| r == msg).unwrap();
            received.remove(pos);
        }
        assert!(received.is_empty());
    }

    #[tokio::test]
    async fn dual_stack_server_and_ipv6_loopback_quic_roundtrip() {
        use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

        let (eps, cert_der) = crate::endpoint::build_dual_stack_server_endpoints(0).unwrap();
        assert!(!eps.is_empty());
        let port = eps[0].local_addr().unwrap().port();
        let has_v6 = eps.iter().any(|ep| ep.local_addr().is_ok_and(|a| a.is_ipv6()));

        let handles: Vec<_> = eps
            .into_iter()
            .map(|ep| {
                tokio::spawn(async move {
                    if let Some(incoming) = ep.accept().await
                        && let Ok(conn) = incoming.await
                    {
                        let tel = Arc::new(BusTelemetryCounters::default());
                        let mut rx = crate::endpoint::spawn_incoming_dispatch(conn, tel);
                        return rx.recv().await;
                    }
                    None
                })
            })
            .collect();

        let mut keep_alive = Vec::new();
        let v4_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
        let (c4_ep, c4_conn) = connect_client_bus(v4_addr, Some(cert_der.clone()))
            .await
            .unwrap();
        let bus4 = QuinnControlBus::new(c4_conn);
        let probe4 = ControlMessage::P1(P1WindowMessage::AudioStreamControl {
            enabled: true,
            prefer_aac_eld: false,
        });
        bus4.send(&probe4).await.unwrap();
        keep_alive.push((c4_ep, bus4));

        if has_v6 {
            let v6_addr = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), port);
            let (c6_ep, c6_conn) = connect_client_bus(v6_addr, Some(cert_der)).await.unwrap();
            let bus6 = QuinnControlBus::new(c6_conn);
            bus6.send(&probe4).await.unwrap();
            keep_alive.push((c6_ep, bus6));
        }

        for h in handles {
            let got = tokio::time::timeout(std::time::Duration::from_secs(5), h)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(got, Some(probe4.clone()));
        }
        drop(keep_alive);
    }

    #[tokio::test]
    async fn tcp_encrypted_bus_upgrade_and_multiplexed_roundtrip() {
        use tokio::io::AsyncWriteExt as _;
        use tokio::net::{TcpListener, TcpStream};

        let token: [u8; 64] = [0x42; 64];
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let srv_task = tokio::spawn(async move {
            let (mut srv_sock, _) = listener.accept().await.unwrap();
            assert!(
                crate::tcp_transport::server_wait_tcp_upgrade(
                    &mut srv_sock,
                    std::time::Duration::from_secs(3),
                )
                .await
            );
            let tel = Arc::new(BusTelemetryCounters::default());
            let (srv_bus, mut ctrl_rx, _guard) =
                crate::tcp_transport::spawn_tcp_bus(srv_sock, TcpRole::Server, &token, tel);
            let got_msg = ctrl_rx.recv().await.unwrap();
            srv_bus
                .send_video_frame(&RawVideoFrame {
                    window_id: 77,
                    pts_us: 1000,
                    is_keyframe: true,
                    is_hevc: true,
                    is_444: true,
                    width_px: 1920,
                    height_px: 1080,
                    annexb: Bytes::from_static(&[0, 0, 0, 1, 0x26, 0x01]),
                })
                .await
                .unwrap();
            srv_bus
                .send_audio_frame(&RawAudioFrame {
                    pts_us: 2000,
                    codec: AudioCodecKind::AacEldSbr,
                    channels: 2,
                    sample_rate_hz: 48_000,
                    magic_cookie: Bytes::from_static(&[0x11, 0x90]),
                    payload: Bytes::from_static(&[0xDE, 0xAD, 0xBE, 0xEF]),
                })
                .await
                .unwrap();
            (got_msg, srv_bus)
        });

        let mut cli_sock = TcpStream::connect(addr).await.unwrap();
        crate::tcp_transport::client_upgrade_tcp_stream(&mut cli_sock)
            .await
            .unwrap();
        let cli_tel = Arc::new(BusTelemetryCounters::default());
        let (cli_bus, _cli_ctrl_rx, mut video_rx, mut audio_rx, cli_guard) =
            crate::tcp_transport::spawn_tcp_bus_with_media(
                cli_sock,
                TcpRole::Client,
                &token,
                cli_tel,
            );
        let session_bus = SessionBus::Tcp(cli_bus.clone());
        assert!(session_bus.is_tcp_fallback());

        let probe = ControlMessage::P0(P0InputMessage::MouseAction {
            window_id: 77,
            kind: MouseActionKind::Down,
            x_norm: 0.5,
            y_norm: 0.25,
            button: 1,
            delta_x: 0.0,
            delta_y: 0.0,
        });
        session_bus.send(&probe).await.unwrap();
        session_bus.send_keepalive_ping().await.unwrap();

        let (srv_got, _srv_bus) = srv_task.await.unwrap();
        assert_eq!(srv_got, probe);
        let v = video_rx.recv().await.unwrap();
        assert_eq!(v.window_id, 77);
        assert!(v.is_keyframe);
        let a = audio_rx.recv().await.unwrap();
        assert_eq!(a.sample_rate_hz, 48_000);
        drop(cli_guard);

        // Tampered raw frame must fail upgrade when invalid magic sent and EOF must return false cleanly.
        let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr2 = listener2.local_addr().unwrap();
        let reject_task = tokio::spawn(async move {
            let (mut s, _) = listener2.accept().await.unwrap();
            crate::tcp_transport::server_wait_tcp_upgrade(&mut s, std::time::Duration::from_secs(1))
                .await
        });
        let mut bad_cli = TcpStream::connect(addr2).await.unwrap();
        bad_cli.write_all(b"NOPE").await.unwrap();
        bad_cli.shutdown().await.unwrap();
        assert!(!reject_task.await.unwrap());

        // Tampered AES-128-GCM ciphertext after valid STCP upgrade must terminate reader cleanly.
        let listener3 = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr3 = listener3.local_addr().unwrap();
        let aead_reject_task = tokio::spawn(async move {
            let (mut s, _) = listener3.accept().await.unwrap();
            assert!(
                crate::tcp_transport::server_wait_tcp_upgrade(
                    &mut s,
                    std::time::Duration::from_secs(2),
                )
                .await
            );
            let tel = Arc::new(BusTelemetryCounters::default());
            let (_bus, mut ctrl_rx, _guard) =
                crate::tcp_transport::spawn_tcp_bus(s, TcpRole::Server, &token, tel);
            ctrl_rx.recv().await
        });
        let mut raw_cli = TcpStream::connect(addr3).await.unwrap();
        crate::tcp_transport::client_upgrade_tcp_stream(&mut raw_cli)
            .await
            .unwrap();
        let mut forged = vec![0, 0, 0, 24];
        forged.extend_from_slice(&[0xFF; 24]);
        raw_cli.write_all(&forged).await.unwrap();
        raw_cli.flush().await.unwrap();
        assert_eq!(aead_reject_task.await.unwrap(), None);
    }
}
