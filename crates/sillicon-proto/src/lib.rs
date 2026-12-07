//! `sillicon-proto`: 100% Clean-Room Network Protocol & Media Transport Layer.
//!
//! Strictly implements documented wire state machines from `docs/cleanroom-spec/`:
//! - TCP `5900` session greeting & ARD authentication (`AuthType 33` SRP / `AuthType 36` DH).
//! - Automatic hardware codec negotiation bypassing `HEVC 4:4:4` blind spots on
//!   Windows AMD consumer GPUs, Android MediaCodec, and `x86_64` / `Paravirt` hosts.
//! - UDP `5900..=5902` SRTP packet framing, RFC 6184 / RFC 7798 RTP packetizer/depacketizer,
//!   sequence wrap-aware reorder buffer, and `PT=101` AAC-ELD-SBR audio demultiplexing.

pub mod discovery;
pub mod handshake;
pub mod rtp_video;
pub mod srtp;

use std::collections::BTreeMap;

use bytes::Bytes;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const DEFAULT_HANDSHAKE_TCP_PORT: u16 = 5900;
pub const DEFAULT_AUDIO_SRTP_UDP_PORT: u16 = 5900;
pub const DEFAULT_VIDEO_DISPLAY0_UDP_PORT: u16 = 5901;
pub const DEFAULT_VIDEO_DISPLAY1_UDP_PORT: u16 = 5902;
pub const RTP_PAYLOAD_TYPE_AAC_ELD_SBR: u8 = 101;

#[derive(Debug, Error)]
pub enum ProtoError {
    #[error("unsupported protocol greeting: {0}")]
    UnsupportedGreeting(String),
    #[error("no mutually supported authentication mechanism")]
    NoCommonAuthMechanism,
    #[error("authentication failed")]
    AuthenticationFailed,
    #[error("no hardware-accelerated codec intersection between host and client")]
    NoCompatibleMediaProfile,
    #[error("malformed RTP packet (len={0}, min=12)")]
    MalformedRtpPacket(usize),
    #[error("SRTP authentication tag verification failed on ssrc={ssrc:#x} seq={seq}")]
    SrtpAuthFailed { ssrc: u32, seq: u16 },
    #[error("invalid handshake state transition from {from:?} on event {event}")]
    InvalidStateTransition {
        from: HandshakePhase,
        event: &'static str,
    },
    #[error("cryptographic failure: {0}")]
    Crypto(&'static str),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Clean-room authentication mechanisms documented in `docs/cleanroom-spec/001-tcp5900-ard-handshake.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum AuthMechanism {
    /// ARD Diffie-Hellman + AES session bootstrap (`SecurityType = 36`).
    ArdDhKeyExchange36 = 36,
    /// ARD SRP-6a mutual authentication (`SecurityType = 33`).
    ArdSrpMutual33 = 33,
}

/// Clean-room TCP `5900` handshake state machine phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HandshakePhase {
    Disconnected,
    AwaitingServerVersion,
    AwaitingSecurityTypes,
    ExchangingAuthMaterial(AuthMechanism),
    NegotiatingVirtualDisplays,
    Established,
}

/// Host execution track probed by `SilliconAgent` at startup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostTrack {
    /// Track A: Genuine `arm64` Apple Silicon macOS delegating zero-overhead capture
    /// to native `screensharingd` (`HEVC RExt 4:4:4` capable).
    AppleSiliconNative,
    /// Track B-HW: `x86_64` Hackintosh or KVM VFIO passthrough with hardware VideoToolbox.
    X86HardwareVideoToolbox,
    /// Track B-Paravirt: Reims `Paravirt` vGPU / Docker (`dockur/macos`), locked to
    /// 1x 1080p/1440p max 4 slots with `libx264 (ultrafast + zerolatency)`.
    ParavirtSoftwareX264,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientPlatform {
    Windows,
    MacOs,
    IosOrIpadOs,
    Android,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GpuVendor {
    Apple,
    Nvidia,
    Intel,
    Amd,
    Qualcomm,
    MediaTek,
    Unknown,
}

/// Client hardware decoder capabilities probed via `sillicon_codec_probe_hw_caps`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientDecodeCaps {
    pub platform: ClientPlatform,
    pub gpu_vendor: GpuVendor,
    pub supports_avc_420_hw: bool,
    pub supports_hevc_420_hw: bool,
    pub supports_hevc_444_8bit_hw: bool,
    pub supports_hevc_444_10bit_hw: bool,
    pub max_displays: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostEncodeCaps {
    pub track: HostTrack,
    pub supports_hevc_444: bool,
    pub supports_hevc_420: bool,
    pub supports_avc_420: bool,
    pub max_virtual_displays: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NegotiatedVideoCodec {
    HevcRext444_10Bit,
    HevcRext444_8Bit,
    HevcMain420Nv12,
    AvcHigh420Nv12,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NegotiatedMediaProfile {
    pub video_codec: NegotiatedVideoCodec,
    pub max_virtual_displays: u8,
    pub paravirt_single_canvas_lock: bool,
    pub audio_pt: u8,
}

/// Enforces Hard Redline #3:
/// - Enables `HEVC RExt 4:4:4` ONLY when host is `AppleSiliconNative` AND client has verified
///   hardware 4:4:4 decode (NVIDIA, Intel, or Apple Silicon/A-series).
/// - Automatically falls back to `4:2:0 (NV12)` when client is Windows AMD consumer GPU,
///   Android (`MediaCodec`), or host is Track B (`x86_64` / `Paravirt`).
pub fn negotiate_media_profile(
    host: &HostEncodeCaps,
    client: &ClientDecodeCaps,
) -> Result<NegotiatedMediaProfile, ProtoError> {
    let paravirt_lock = host.track == HostTrack::ParavirtSoftwareX264;
    let max_virtual_displays = if paravirt_lock {
        1
    } else {
        host.max_virtual_displays.min(client.max_displays).clamp(1, 2)
    };

    let client_blindspot_blocks_444 = matches!(client.platform, ClientPlatform::Android)
        || (client.platform == ClientPlatform::Windows && client.gpu_vendor == GpuVendor::Amd);

    let can_use_444 = host.track == HostTrack::AppleSiliconNative
        && host.supports_hevc_444
        && !client_blindspot_blocks_444;

    let video_codec = if can_use_444 && client.supports_hevc_444_10bit_hw {
        NegotiatedVideoCodec::HevcRext444_10Bit
    } else if can_use_444 && client.supports_hevc_444_8bit_hw {
        NegotiatedVideoCodec::HevcRext444_8Bit
    } else if !paravirt_lock && host.supports_hevc_420 && client.supports_hevc_420_hw {
        NegotiatedVideoCodec::HevcMain420Nv12
    } else if host.supports_avc_420 && client.supports_avc_420_hw {
        NegotiatedVideoCodec::AvcHigh420Nv12
    } else {
        return Err(ProtoError::NoCompatibleMediaProfile);
    };

    Ok(NegotiatedMediaProfile {
        video_codec,
        max_virtual_displays,
        paravirt_single_canvas_lock: paravirt_lock,
        audio_pt: RTP_PAYLOAD_TYPE_AAC_ELD_SBR,
    })
}

/// Parsed RFC 3550 RTP fixed header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RtpHeader {
    pub version: u8,
    pub padding: bool,
    pub extension: bool,
    pub csrc_count: u8,
    pub marker: bool,
    pub payload_type: u8,
    pub sequence_number: u16,
    pub timestamp: u32,
    pub ssrc: u32,
}

impl RtpHeader {
    pub fn parse(packet: &[u8]) -> Result<(Self, &[u8]), ProtoError> {
        if packet.len() < 12 {
            return Err(ProtoError::MalformedRtpPacket(packet.len()));
        }
        let b0 = packet[0];
        let b1 = packet[1];
        let csrc_count = b0 & 0x0F;
        let header_len = 12usize + usize::from(csrc_count) * 4;
        if packet.len() < header_len {
            return Err(ProtoError::MalformedRtpPacket(packet.len()));
        }

        let hdr = Self {
            version: b0 >> 6,
            padding: (b0 & 0x20) != 0,
            extension: (b0 & 0x10) != 0,
            csrc_count,
            marker: (b1 & 0x80) != 0,
            payload_type: b1 & 0x7F,
            sequence_number: u16::from_be_bytes([packet[2], packet[3]]),
            timestamp: u32::from_be_bytes([packet[4], packet[5], packet[6], packet[7]]),
            ssrc: u32::from_be_bytes([packet[8], packet[9], packet[10], packet[11]]),
        };
        Ok((hdr, &packet[header_len..]))
    }
}

/// Complete access unit reassembled from RTP packets for direct submission into `native-codec`.
#[derive(Debug, Clone)]
pub struct EncodedAccessUnit {
    pub virtual_display_id: u8,
    pub rtp_timestamp: u32,
    pub pts_us: u64,
    pub is_keyframe: bool,
    pub bitstream: Bytes,
}

/// Trait implemented by SRTP UDP media receivers (`5900..=5902` or Track B custom RTP).
pub trait MediaTransport: Send + Sync {
    fn decrypt_and_push_datagram(
        &mut self,
        port: u16,
        raw_srtp_datagram: &[u8],
    ) -> Result<Option<EncodedAccessUnit>, ProtoError>;

    fn take_pending_nack_sequences(&mut self) -> Vec<u16>;
}

/// Wrap-around safe RTP reorder & gap tracking window.
#[derive(Debug, Default)]
pub struct RtpReorderQueue {
    highest_extended_seq: Option<u64>,
    window: BTreeMap<u64, (RtpHeader, Bytes)>,
}

impl RtpReorderQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn extend_sequence(&self, seq: u16) -> u64 {
        let Some(ref_ext) = self.highest_extended_seq else {
            return u64::from(seq);
        };
        let ref_low = (ref_ext & 0xFFFF) as u16;
        let delta = seq.wrapping_sub(ref_low) as i16;
        (ref_ext as i64 + i64::from(delta)).max(0) as u64
    }

    pub fn insert(&mut self, header: RtpHeader, payload: Bytes) -> u64 {
        let ext_seq = self.extend_sequence(header.sequence_number);
        if self.highest_extended_seq.is_none_or(|cur| ext_seq > cur) {
            self.highest_extended_seq = Some(ext_seq);
        }
        self.window.insert(ext_seq, (header, payload));
        ext_seq
    }

    pub fn buffered_len(&self) -> usize {
        self.window.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handshake::{ClientCredentials, run_client_handshake, run_server_handshake};
    use crate::rtp_video::{SrtpMediaReceiver, VideoRtpFormat, VideoRtpPacketizer};
    use crate::srtp::SrtpContext;

    fn apple_silicon_host() -> HostEncodeCaps {
        HostEncodeCaps {
            track: HostTrack::AppleSiliconNative,
            supports_hevc_444: true,
            supports_hevc_420: true,
            supports_avc_420: true,
            max_virtual_displays: 2,
        }
    }

    #[test]
    fn selects_hevc_444_for_apple_silicon_to_nvidia_windows() {
        let client = ClientDecodeCaps {
            platform: ClientPlatform::Windows,
            gpu_vendor: GpuVendor::Nvidia,
            supports_avc_420_hw: true,
            supports_hevc_420_hw: true,
            supports_hevc_444_8bit_hw: true,
            supports_hevc_444_10bit_hw: true,
            max_displays: 2,
        };
        let profile = negotiate_media_profile(&apple_silicon_host(), &client).unwrap();
        assert_eq!(profile.video_codec, NegotiatedVideoCodec::HevcRext444_10Bit);
        assert_eq!(profile.max_virtual_displays, 2);
    }

    #[test]
    fn downgrades_windows_amd_and_android_to_hevc_420() {
        let amd_win = ClientDecodeCaps {
            platform: ClientPlatform::Windows,
            gpu_vendor: GpuVendor::Amd,
            supports_avc_420_hw: true,
            supports_hevc_420_hw: true,
            supports_hevc_444_8bit_hw: true,
            supports_hevc_444_10bit_hw: false,
            max_displays: 2,
        };
        let android = ClientDecodeCaps {
            platform: ClientPlatform::Android,
            gpu_vendor: GpuVendor::Qualcomm,
            supports_avc_420_hw: true,
            supports_hevc_420_hw: true,
            supports_hevc_444_8bit_hw: false,
            supports_hevc_444_10bit_hw: false,
            max_displays: 1,
        };

        assert_eq!(
            negotiate_media_profile(&apple_silicon_host(), &amd_win)
                .unwrap()
                .video_codec,
            NegotiatedVideoCodec::HevcMain420Nv12
        );
        assert_eq!(
            negotiate_media_profile(&apple_silicon_host(), &android)
                .unwrap()
                .video_codec,
            NegotiatedVideoCodec::HevcMain420Nv12
        );
    }

    #[test]
    fn locks_paravirt_host_to_single_canvas_avc_420() {
        let paravirt = HostEncodeCaps {
            track: HostTrack::ParavirtSoftwareX264,
            supports_hevc_444: false,
            supports_hevc_420: false,
            supports_avc_420: true,
            max_virtual_displays: 2,
        };
        let mac_client = ClientDecodeCaps {
            platform: ClientPlatform::MacOs,
            gpu_vendor: GpuVendor::Apple,
            supports_avc_420_hw: true,
            supports_hevc_420_hw: true,
            supports_hevc_444_8bit_hw: true,
            supports_hevc_444_10bit_hw: true,
            max_displays: 2,
        };
        let profile = negotiate_media_profile(&paravirt, &mac_client).unwrap();
        assert_eq!(profile.video_codec, NegotiatedVideoCodec::AvcHigh420Nv12);
        assert_eq!(profile.max_virtual_displays, 1);
        assert!(profile.paravirt_single_canvas_lock);
    }

    #[test]
    fn rtp_reorder_handles_u16_wraparound() {
        let mut q = RtpReorderQueue::new();
        let mk_hdr = |seq: u16| RtpHeader {
            version: 2,
            padding: false,
            extension: false,
            csrc_count: 0,
            marker: false,
            payload_type: 96,
            sequence_number: seq,
            timestamp: 9000,
            ssrc: 0xDEAD_BEEF,
        };
        assert_eq!(q.insert(mk_hdr(65535), Bytes::from_static(b"a")), 65535);
        assert_eq!(q.insert(mk_hdr(0), Bytes::from_static(b"b")), 65536);
        assert_eq!(q.insert(mk_hdr(65534), Bytes::from_static(b"c")), 65534);
        assert_eq!(q.buffered_len(), 3);
    }

    #[tokio::test]
    async fn async_cleanroom_handshake_derives_matching_srtp_keys() {
        let (mut cli_io, mut srv_io) = tokio::io::duplex(8192);
        let host_caps = apple_silicon_host();
        let client_caps = ClientDecodeCaps {
            platform: ClientPlatform::Windows,
            gpu_vendor: GpuVendor::Nvidia,
            supports_avc_420_hw: true,
            supports_hevc_420_hw: true,
            supports_hevc_444_8bit_hw: true,
            supports_hevc_444_10bit_hw: true,
            max_displays: 2,
        };
        let creds = ClientCredentials {
            username: "tauri".into(),
            password: "sillicon-dev-password".into(),
            preferred_auth: AuthMechanism::ArdSrpMutual33,
        };

        let srv_task = tokio::spawn(async move {
            run_server_handshake(&mut srv_io, &host_caps, |u, p| {
                u == "tauri" && p == "sillicon-dev-password"
            })
            .await
        });

        let cli_out = run_client_handshake(&mut cli_io, &creds, &client_caps)
            .await
            .unwrap();
        let srv_out = srv_task.await.unwrap().unwrap();

        assert_eq!(cli_out.keys, srv_out.keys);
        assert_ne!(cli_out.keys.handshake_aead_key, [0u8; 32]);
        assert_ne!(cli_out.keys.quic_session_token, [0u8; 64]);
        assert_eq!(
            cli_out.media_profile.video_codec,
            NegotiatedVideoCodec::HevcRext444_10Bit
        );
    }

    #[test]
    fn srtp_fua_fragmentation_reassembly_and_tamper_rejection() {
        let key = [0x11u8; 16];
        let salt = [0x22u8; 14];
        let mut sender_srtp = SrtpContext::from_master(key, salt);
        let receiver_srtp = SrtpContext::from_master(key, salt);
        let mut receiver = SrtpMediaReceiver::new(receiver_srtp, 0, VideoRtpFormat::H264);

        let mut big_idr = vec![0, 0, 0, 1, 0x65]; // H.264 IDR NALU
        big_idr.extend((0..3500u32).map(|i| (i & 0xFF) as u8));

        let mut packetizer = VideoRtpPacketizer::new(VideoRtpFormat::H264, 0xCAFE_BABE, 1000);
        let rtp_pkts = packetizer.packetize_access_unit(&big_idr, 90_000);
        assert!(rtp_pkts.len() >= 4);

        // Tamper check on packet 0
        let mut sealed0 = sender_srtp.seal_rtp(&rtp_pkts[0]).unwrap();
        let last_idx = sealed0.len() - 1;
        sealed0[last_idx] ^= 0xFF;
        assert!(matches!(
            receiver.decrypt_and_push_datagram(5901, &sealed0),
            Err(ProtoError::SrtpAuthFailed { .. })
        ));
        // Restore packet 0 and send full frame
        sealed0[last_idx] ^= 0xFF;

        let mut reassembled = None;
        assert!(receiver.decrypt_and_push_datagram(5901, &sealed0).unwrap().is_none());
        for pkt in &rtp_pkts[1..] {
            let sealed = sender_srtp.seal_rtp(pkt).unwrap();
            reassembled = receiver.decrypt_and_push_datagram(5901, &sealed).unwrap();
        }
        let au = reassembled.expect("final marker packet emits access unit");
        assert!(au.is_keyframe);
        assert_eq!(au.bitstream.as_ref(), big_idr.as_slice());
    }
}
