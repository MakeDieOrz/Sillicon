# Clean-Room Protocol Specifications (`docs/cleanroom-spec/`)

> **COMPLIANCE NOTICE (HARD REDLINE #1)**
> All specifications in this directory MUST be authored exclusively from:
> 1. Public IETF RFCs (RFC 3550 RTP, RFC 3711 SRTP, RFC 7798 RTP Payload for HEVC, RFC 6184 RTP Payload for H.264, RFC 6143 RFB Community Spec, RFC 9000 QUIC).
> 2. Apple public developer documentation (`VideoToolbox`, `AudioToolbox`, `CoreGraphics`, `ScreenCaptureKit`, `HIDDriverKit`).
> 3. First-party black-box packet captures (`tcpdump` / Wireshark) conducted against genuine macOS hosts owned by the contributor, analyzed purely as input/output wire state machines.
>
> **STRICTLY FORBIDDEN**: Reading, quoting, translating, or deriving field names from any `AGPL-3.0` / `GPLv3` codebase (including `iShareScreen` or GPL VNC clients/servers).

---

## Specification Index

| Spec ID | Document (Planned / Active) | Scope | Status |
| :--- | :--- | :--- | :--- |
| `SPEC-001` | `001-tcp5900-ard-handshake.md` | RFB 3.889 greeting, security type negotiation (`AuthType 33` / `AuthType 36` SRP/DH key exchange), encrypted session bootstrap | Template Ready (M0) |
| `SPEC-002` | `002-virtual-display-negotiation.md` | Multi-display geometry advertisement, `4K @2x` HiDPI vs `@1x` mode switching, `HEVC 4:4:4` vs `4:2:0` capability flags | Template Ready (M0) |
| `SPEC-003` | `003-srtp-video-audio-transport.md` | UDP `5900~5902` SRTP keying, RTP sequence/timestamp wraparound, NACK/PLI recovery, `PT=101` AAC-ELD-SBR framing | Template Ready (M0) |

---

## Clean-Room Specification Recording Template

Every protocol specification document added to `docs/cleanroom-spec/` **must** include the provenance header and black-box verification sections below:

```markdown
# SPEC-XXX: <Title>

## 1. Clean-Room Provenance Attestation
- **Author(s)**: <GitHub Handle>
- **Date**: YYYY-MM-DD
- **Primary Sources**:
  - [ ] Public RFC / Standard: <Citation>
  - [ ] Official Vendor Documentation: <URL / Header Path>
  - [ ] First-Party Black-Box Capture: <Host macOS Version, Client OS, Capture Hash>
- **Zero-Taint Declaration**: Confirmed zero reference to any AGPL/GPL source code.

## 2. Transport & Port Binding
- **Protocol**: TCP / UDP
- **Default Port(s)**: ...
- **Byte Order**: Network Byte Order (Big-Endian) unless explicitly noted.

## 3. Wire Frame Layout
(Bit/byte offsets, fixed magic values, length fields, AEAD/SRTP tag lengths)

## 4. Deterministic State Machine
(States, Stimulus Events, Wire Emissions, Timeout/Error Transitions)

## 5. Test Vectors
(Sanitized synthetic byte vectors for unit tests in `crates/sillicon-proto`)
```
