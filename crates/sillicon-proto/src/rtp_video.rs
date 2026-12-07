//! Clean-room RFC 6184 (H.264) & RFC 7798 (HEVC) Annex-B RTP packetizer & depacketizer (`SPEC-003`).

use bytes::{BufMut, Bytes, BytesMut};

use crate::{EncodedAccessUnit, ProtoError, RtpHeader};

pub const RTP_PT_H264: u8 = 96;
pub const RTP_PT_HEVC: u8 = 97;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoRtpFormat {
    H264,
    Hevc,
}

impl VideoRtpFormat {
    pub const fn payload_type(self) -> u8 {
        match self {
            Self::H264 => RTP_PT_H264,
            Self::Hevc => RTP_PT_HEVC,
        }
    }
}

/// Splits an Annex-B byte stream (`00 00 01` or `00 00 00 01`) into raw NAL units.
pub fn split_annexb_nalus(bitstream: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0usize;
    while i + 2 < bitstream.len() {
        if bitstream[i] == 0 && bitstream[i + 1] == 0 {
            if bitstream[i + 2] == 1 {
                starts.push((i, i + 3));
                i += 3;
                continue;
            } else if i + 3 < bitstream.len() && bitstream[i + 2] == 0 && bitstream[i + 3] == 1 {
                starts.push((i, i + 4));
                i += 4;
                continue;
            }
        }
        i += 1;
    }

    if starts.is_empty() {
        return if bitstream.is_empty() {
            Vec::new()
        } else {
            vec![bitstream]
        };
    }

    let mut nalus = Vec::with_capacity(starts.len());
    for idx in 0..starts.len() {
        let body_start = starts[idx].1;
        let body_end = if idx + 1 < starts.len() {
            starts[idx + 1].0
        } else {
            bitstream.len()
        };
        if body_end > body_start {
            nalus.push(&bitstream[body_start..body_end]);
        }
    }
    nalus
}

/// Packetizes Annex-B access units into RFC 6184 / RFC 7798 RTP packets.
#[derive(Debug)]
pub struct VideoRtpPacketizer {
    format: VideoRtpFormat,
    ssrc: u32,
    mtu_payload: usize,
    next_seq: u16,
}

impl VideoRtpPacketizer {
    pub fn new(format: VideoRtpFormat, ssrc: u32, mtu_payload: usize) -> Self {
        Self {
            format,
            ssrc,
            mtu_payload: mtu_payload.max(64),
            next_seq: 1,
        }
    }

    pub fn packetize_access_unit(&mut self, annexb: &[u8], rtp_timestamp: u32) -> Vec<Vec<u8>> {
        let nalus = split_annexb_nalus(annexb);
        let mut packets = Vec::new();

        for (nal_idx, nal) in nalus.iter().enumerate() {
            let is_last_nal = nal_idx + 1 == nalus.len();
            if nal.len() <= self.mtu_payload {
                packets.push(self.build_rtp_packet(rtp_timestamp, is_last_nal, nal));
            } else {
                self.fragment_nal(nal, rtp_timestamp, is_last_nal, &mut packets);
            }
        }
        packets
    }

    fn fragment_nal(
        &mut self,
        nal: &[u8],
        rtp_timestamp: u32,
        is_last_nal: bool,
        out: &mut Vec<Vec<u8>>,
    ) {
        match self.format {
            VideoRtpFormat::H264 => {
                let nal_hdr = nal[0];
                let fu_indicator = (nal_hdr & 0xE0) | 28;
                let nal_type = nal_hdr & 0x1F;
                let max_frag = self.mtu_payload - 2;
                let body = &nal[1..];
                let chunks: Vec<&[u8]> = body.chunks(max_frag).collect();
                for (i, chunk) in chunks.iter().enumerate() {
                    let start = i == 0;
                    let end = i + 1 == chunks.len();
                    let fu_hdr = ((start as u8) << 7) | ((end as u8) << 6) | nal_type;
                    let mut payload = Vec::with_capacity(2 + chunk.len());
                    payload.push(fu_indicator);
                    payload.push(fu_hdr);
                    payload.extend_from_slice(chunk);
                    out.push(self.build_rtp_packet(rtp_timestamp, is_last_nal && end, &payload));
                }
            }
            VideoRtpFormat::Hevc => {
                if nal.len() < 2 {
                    return;
                }
                let h0 = nal[0];
                let h1 = nal[1];
                let nal_type = (h0 >> 1) & 0x3F;
                let fu_h0 = (h0 & 0x81) | (49 << 1);
                let max_frag = self.mtu_payload - 3;
                let body = &nal[2..];
                let chunks: Vec<&[u8]> = body.chunks(max_frag).collect();
                for (i, chunk) in chunks.iter().enumerate() {
                    let start = i == 0;
                    let end = i + 1 == chunks.len();
                    let fu_hdr = ((start as u8) << 7) | ((end as u8) << 6) | nal_type;
                    let mut payload = Vec::with_capacity(3 + chunk.len());
                    payload.push(fu_h0);
                    payload.push(h1);
                    payload.push(fu_hdr);
                    payload.extend_from_slice(chunk);
                    out.push(self.build_rtp_packet(rtp_timestamp, is_last_nal && end, &payload));
                }
            }
        }
    }

    fn build_rtp_packet(&mut self, ts: u32, marker: bool, payload: &[u8]) -> Vec<u8> {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);

        let mut pkt = Vec::with_capacity(12 + payload.len());
        pkt.push(0x80); // V=2
        let m_bit = if marker { 0x80 } else { 0x00 };
        pkt.push(m_bit | (self.format.payload_type() & 0x7F));
        pkt.extend_from_slice(&seq.to_be_bytes());
        pkt.extend_from_slice(&ts.to_be_bytes());
        pkt.extend_from_slice(&self.ssrc.to_be_bytes());
        pkt.extend_from_slice(payload);
        pkt
    }
}

/// Reassembles RFC 6184 / RFC 7798 RTP packets into complete Annex-B `EncodedAccessUnit`s.
#[derive(Debug)]
pub struct VideoRtpDepacketizer {
    virtual_display_id: u8,
    format: VideoRtpFormat,
    active_ts: Option<u32>,
    last_seq: Option<u16>,
    pending_nacks: Vec<u16>,
    frame_buf: BytesMut,
    fu_buf: BytesMut,
    fu_active: bool,
    saw_keyframe: bool,
}

impl VideoRtpDepacketizer {
    pub fn new(virtual_display_id: u8, format: VideoRtpFormat) -> Self {
        Self {
            virtual_display_id,
            format,
            active_ts: None,
            last_seq: None,
            pending_nacks: Vec::new(),
            frame_buf: BytesMut::with_capacity(64 * 1024),
            fu_buf: BytesMut::with_capacity(32 * 1024),
            fu_active: false,
            saw_keyframe: false,
        }
    }

    pub fn take_pending_nacks(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.pending_nacks)
    }

    pub fn push_rtp_packet(&mut self, rtp_packet: &[u8]) -> Result<Option<EncodedAccessUnit>, ProtoError> {
        let (hdr, payload) = RtpHeader::parse(rtp_packet)?;
        self.track_sequence_gap(hdr.sequence_number);

        if self.active_ts != Some(hdr.timestamp) {
            self.frame_buf.clear();
            self.fu_buf.clear();
            self.fu_active = false;
            self.saw_keyframe = false;
            self.active_ts = Some(hdr.timestamp);
        }

        if payload.is_empty() {
            return Ok(None);
        }

        match self.format {
            VideoRtpFormat::H264 => self.ingest_h264(payload),
            VideoRtpFormat::Hevc => self.ingest_hevc(payload),
        }

        if hdr.marker && !self.frame_buf.is_empty() {
            let bitstream = self.frame_buf.split().freeze();
            let au = EncodedAccessUnit {
                virtual_display_id: self.virtual_display_id,
                rtp_timestamp: hdr.timestamp,
                pts_us: u64::from(hdr.timestamp) * 1000 / 90,
                is_keyframe: self.saw_keyframe,
                bitstream,
            };
            self.saw_keyframe = false;
            self.active_ts = None;
            return Ok(Some(au));
        }

        Ok(None)
    }

    fn track_sequence_gap(&mut self, seq: u16) {
        if let Some(prev) = self.last_seq {
            let gap = seq.wrapping_sub(prev);
            if gap > 1 && gap < 64 {
                for offset in 1..gap {
                    self.pending_nacks.push(prev.wrapping_add(offset));
                }
            }
        }
        self.last_seq = Some(seq);
    }

    fn ingest_h264(&mut self, payload: &[u8]) {
        let nal_type = payload[0] & 0x1F;
        if nal_type == 28 && payload.len() >= 2 {
            // FU-A
            let fu_hdr = payload[1];
            let start = (fu_hdr & 0x80) != 0;
            let end = (fu_hdr & 0x40) != 0;
            let orig_type = fu_hdr & 0x1F;
            if orig_type == 5 {
                self.saw_keyframe = true;
            }
            if start {
                self.fu_buf.clear();
                self.fu_buf.put_slice(&[0, 0, 0, 1]);
                self.fu_buf.put_u8((payload[0] & 0xE0) | orig_type);
                self.fu_active = true;
            }
            if self.fu_active {
                self.fu_buf.put_slice(&payload[2..]);
                if end {
                    self.frame_buf.put_slice(&self.fu_buf);
                    self.fu_buf.clear();
                    self.fu_active = false;
                }
            }
        } else {
            if matches!(nal_type, 5 | 7 | 8) {
                self.saw_keyframe = true;
            }
            self.frame_buf.put_slice(&[0, 0, 0, 1]);
            self.frame_buf.put_slice(payload);
        }
    }

    fn ingest_hevc(&mut self, payload: &[u8]) {
        if payload.len() < 2 {
            return;
        }
        let nal_type = (payload[0] >> 1) & 0x3F;
        if nal_type == 49 && payload.len() >= 3 {
            let fu_hdr = payload[2];
            let start = (fu_hdr & 0x80) != 0;
            let end = (fu_hdr & 0x40) != 0;
            let orig_type = fu_hdr & 0x3F;
            if matches!(orig_type, 19 | 20 | 21) {
                self.saw_keyframe = true;
            }
            if start {
                self.fu_buf.clear();
                self.fu_buf.put_slice(&[0, 0, 0, 1]);
                let orig_h0 = (payload[0] & 0x81) | (orig_type << 1);
                self.fu_buf.put_u8(orig_h0);
                self.fu_buf.put_u8(payload[1]);
                self.fu_active = true;
            }
            if self.fu_active {
                self.fu_buf.put_slice(&payload[3..]);
                if end {
                    self.frame_buf.put_slice(&self.fu_buf);
                    self.fu_buf.clear();
                    self.fu_active = false;
                }
            }
        } else {
            if matches!(nal_type, 19..=21 | 32..=34) {
                self.saw_keyframe = true;
            }
            self.frame_buf.put_slice(&[0, 0, 0, 1]);
            self.frame_buf.put_slice(payload);
        }
    }
}

/// Concrete SRTP + RTP media receiver implementing `crate::MediaTransport`.
#[derive(Debug)]
pub struct SrtpMediaReceiver {
    srtp: crate::srtp::SrtpContext,
    depacketizer: VideoRtpDepacketizer,
}

impl SrtpMediaReceiver {
    pub fn new(
        srtp: crate::srtp::SrtpContext,
        virtual_display_id: u8,
        format: VideoRtpFormat,
    ) -> Self {
        Self {
            srtp,
            depacketizer: VideoRtpDepacketizer::new(virtual_display_id, format),
        }
    }
}

impl crate::MediaTransport for SrtpMediaReceiver {
    fn decrypt_and_push_datagram(
        &mut self,
        _port: u16,
        raw_srtp_datagram: &[u8],
    ) -> Result<Option<EncodedAccessUnit>, ProtoError> {
        let (_hdr, rtp_plain) = self.srtp.open_srtp(raw_srtp_datagram)?;
        self.depacketizer.push_rtp_packet(&rtp_plain)
    }

    fn take_pending_nack_sequences(&mut self) -> Vec<u16> {
        self.depacketizer.take_pending_nacks()
    }
}

pub fn wrap_single_nalu_annexb(nalu: &[u8]) -> Bytes {
    let mut out = BytesMut::with_capacity(4 + nalu.len());
    out.put_slice(&[0, 0, 0, 1]);
    out.put_slice(nalu);
    out.freeze()
}
