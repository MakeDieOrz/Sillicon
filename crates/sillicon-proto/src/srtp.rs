//! Clean-room RFC 3711 SRTP packet sealing & verification (`SPEC-003`).

use aws_lc_rs::hmac;

use crate::{ProtoError, RtpHeader};

const SRTP_TAG_LEN: usize = 10;

/// Minimal RFC 3711-aligned SRTP cipher + HMAC-SHA1-80 authentication context.
#[derive(Debug, Clone)]
pub struct SrtpContext {
    enc_key: [u8; 16],
    auth_key: [u8; 20],
    salt: [u8; 14],
    roc: u32,
    highest_seq: Option<u16>,
}

impl SrtpContext {
    pub fn from_master(master_key: [u8; 16], master_salt: [u8; 14]) -> Self {
        // Derive session enc_key (label 0x00) & auth_key (label 0x01) deterministically via HMAC-SHA256
        let prf_key = hmac::Key::new(hmac::HMAC_SHA256, &master_key);
        let mut enc_input = [0u8; 15];
        enc_input[..14].copy_from_slice(&master_salt);
        enc_input[14] = 0x00;
        let enc_tag = hmac::sign(&prf_key, &enc_input);

        let mut auth_input = [0u8; 15];
        auth_input[..14].copy_from_slice(&master_salt);
        auth_input[14] = 0x01;
        let auth_tag = hmac::sign(&prf_key, &auth_input);

        let mut enc_key = [0u8; 16];
        enc_key.copy_from_slice(&enc_tag.as_ref()[..16]);

        let mut auth_key = [0u8; 20];
        auth_key.copy_from_slice(&auth_tag.as_ref()[..20]);

        Self {
            enc_key,
            auth_key,
            salt: master_salt,
            roc: 0,
            highest_seq: None,
        }
    }

    fn estimate_roc(&self, seq: u16) -> (u32, bool) {
        let Some(s_l) = self.highest_seq else {
            return (self.roc, true);
        };
        if s_l < 32768 {
            if seq.wrapping_sub(s_l) > 32768 {
                (self.roc.saturating_sub(1), false)
            } else {
                (self.roc, seq > s_l)
            }
        } else if s_l.wrapping_sub(32768) > seq {
            (self.roc.saturating_add(1), true)
        } else {
            (self.roc, seq > s_l)
        }
    }

    fn xor_keystream(&self, ssrc: u32, roc: u32, seq: u16, data: &mut [u8]) {
        let k = hmac::Key::new(hmac::HMAC_SHA256, &self.enc_key);
        let mut iv = [0u8; 28];
        iv[..14].copy_from_slice(&self.salt);
        iv[14..18].copy_from_slice(&ssrc.to_be_bytes());
        iv[18..22].copy_from_slice(&roc.to_be_bytes());
        iv[22..24].copy_from_slice(&seq.to_be_bytes());

        let mut offset = 0usize;
        let mut block_ctr = 0u32;
        while offset < data.len() {
            iv[24..28].copy_from_slice(&block_ctr.to_be_bytes());
            let block = hmac::sign(&k, &iv);
            let block_bytes = block.as_ref();
            let take = (data.len() - offset).min(block_bytes.len());
            for i in 0..take {
                data[offset + i] ^= block_bytes[i];
            }
            offset += take;
            block_ctr = block_ctr.wrapping_add(1);
        }
    }

    fn compute_tag(&self, authenticated_portion: &[u8], roc: u32) -> [u8; SRTP_TAG_LEN] {
        let k = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &self.auth_key);
        let mut ctx = hmac::Context::with_key(&k);
        ctx.update(authenticated_portion);
        ctx.update(&roc.to_be_bytes());
        let full = ctx.sign();
        let mut out = [0u8; SRTP_TAG_LEN];
        out.copy_from_slice(&full.as_ref()[..SRTP_TAG_LEN]);
        out
    }

    /// Encrypts an RTP packet (`header || payload`) and appends the 10-byte SRTP auth tag.
    pub fn seal_rtp(&mut self, rtp_packet: &[u8]) -> Result<Vec<u8>, ProtoError> {
        let (hdr, payload) = RtpHeader::parse(rtp_packet)?;
        let header_len = rtp_packet.len() - payload.len();
        let (roc, advance) = self.estimate_roc(hdr.sequence_number);

        let mut out = Vec::with_capacity(rtp_packet.len() + SRTP_TAG_LEN);
        out.extend_from_slice(&rtp_packet[..header_len]);
        out.extend_from_slice(payload);
        self.xor_keystream(hdr.ssrc, roc, hdr.sequence_number, &mut out[header_len..]);

        let tag = self.compute_tag(&out, roc);
        out.extend_from_slice(&tag);

        if advance {
            self.roc = roc;
            self.highest_seq = Some(hdr.sequence_number);
        }
        Ok(out)
    }

    /// Verifies the 10-byte SRTP auth tag and decrypts the RTP packet in-place.
    pub fn open_srtp(&mut self, srtp_packet: &[u8]) -> Result<(RtpHeader, Vec<u8>), ProtoError> {
        if srtp_packet.len() < 12 + SRTP_TAG_LEN {
            return Err(ProtoError::MalformedRtpPacket(srtp_packet.len()));
        }
        let body_len = srtp_packet.len() - SRTP_TAG_LEN;
        let (hdr, enc_payload) = RtpHeader::parse(&srtp_packet[..body_len])?;
        let header_len = body_len - enc_payload.len();
        let (roc, advance) = self.estimate_roc(hdr.sequence_number);

        let expected = self.compute_tag(&srtp_packet[..body_len], roc);
        let actual = &srtp_packet[body_len..];
        if !constant_time_eq(&expected, actual) {
            return Err(ProtoError::SrtpAuthFailed {
                ssrc: hdr.ssrc,
                seq: hdr.sequence_number,
            });
        }

        let mut plain_payload = enc_payload.to_vec();
        self.xor_keystream(hdr.ssrc, roc, hdr.sequence_number, &mut plain_payload);

        let mut full_rtp = Vec::with_capacity(body_len);
        full_rtp.extend_from_slice(&srtp_packet[..header_len]);
        full_rtp.extend_from_slice(&plain_payload);

        if advance {
            self.roc = roc;
            self.highest_seq = Some(hdr.sequence_number);
        }

        Ok((hdr, full_rtp))
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
