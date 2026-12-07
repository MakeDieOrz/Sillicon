# SPEC-003: Clean-Room SRTP Media Transport & RTP Video/Audio Framing

## 1. Clean-Room Provenance Attestation
- **Author(s)**: Sillicon Core Architecture Team (`makedieorz/sillicon`)
- **Date**: 2026-11-25
- **Primary Sources**:
  - [x] Public RFC / Standard: RFC 3550 (RTP), RFC 3711 (SRTP), RFC 6184 (RTP Payload Format for H.264 Video), RFC 7798 (RTP Payload Format for HEVC), RFC 3640 / RFC 4585 (NACK/PLI)
- **Zero-Taint Declaration**: Confirmed zero reference to any AGPL/GPL source code.

## 2. Transport & Port Binding
- **Protocol**: UDP (SRTP)
- **Default Ports**:
  - `5900`: Audio (`PT = 101`, `AAC-ELD-SBR`)
  - `5901`: Virtual Display #0 Video (`PT = 96` H.264 / `PT = 97` HEVC)
  - `5902`: Virtual Display #1 Video (`PT = 96` / `PT = 97`)
- **Byte Order**: Network Byte Order (Big-Endian).

## 3. Wire Frame Layout

### 3.1 SRTP Packet Layout (RFC 3711 Profile)
```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|V=2|P|X|  CC   |M|     PT      |       Sequence Number         |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                           Timestamp                           |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|           Synchronization Source (SSRC) identifier            |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                     Encrypted RTP Payload                     |
|                              ...                              |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|             Authentication Tag (10 bytes / 80 bits)           |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```
- **Cipher**: AES-128-CTR derived from `srtp_master_key` & `srtp_master_salt` with 48-bit packet index `i = (ROC << 16) | seq`.
- **Integrity**: HMAC-SHA1-80 over `RTP Header || Encrypted Payload || ROC (4B BE)`.

### 3.2 Video Access Unit Fragmentation (RFC 6184 & RFC 7798)
- **H.264 (`PT=96`)**:
  - Single NAL (`type 1..23`): sent intact if `len <= MTU_PAYLOAD`.
  - `FU-A` (`type = 28`): 1-byte FU indicator (`(nal_hdr & 0xE0) | 28`) + 1-byte FU header (`S|E|0|nal_type`).
- **HEVC (`PT=97`)**:
  - Single NAL (`type 0..47`): 2-byte NAL header intact.
  - `FU` (`type = 49`): 2-byte FU PayloadHdr (`(nal_hdr0 & 0x81) | (49 << 1)`, `nal_hdr1`) + 1-byte FU header (`S|E|fu_type`).
- End-of-Access-Unit signaled by RTP `Marker (M = 1)`.

## 4. Deterministic State Machine
- Receiver tracks `highest_extended_seq` via RFC 3711 Appendix A ROC estimation.
- Missing sequence gaps inside an active frame timestamp register NACK requests (`take_pending_nack_sequences`).
- Complete frames (`M == 1` with contiguous NAL chain) emit `EncodedAccessUnit` directly to `native-codec`.

## 5. Test Vectors
- Tampered ciphertext or auth tag MUST fail `open_srtp` with `ProtoError::SrtpAuthFailed`.
- Multi-packet Annex-B IDR frame fragmented at `MTU = 1200` bytes MUST reassemble bit-for-bit identical Annex-B `0x00000001` start-coded NALUs.
