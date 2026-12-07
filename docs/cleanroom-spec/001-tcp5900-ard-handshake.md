# SPEC-001: Clean-Room TCP 5900 Session Greeting & ARD Authentication

## 1. Clean-Room Provenance Attestation
- **Author(s)**: Sillicon Core Architecture Team (`makedieorz/sillicon`)
- **Date**: 2026-11-25
- **Primary Sources**:
  - [x] Public RFC / Standard: RFC 6143 (The Remote Framebuffer Protocol), RFC 5869 (HKDF), RFC 7748 (Elliptic Curves for Security — X25519), RFC 5116 (AEAD AES-GCM)
  - [x] Official Vendor Documentation: Apple Platform Security & Screen Sharing Authentication Model
  - [x] First-Party Black-Box Capture: Observed RFB 3.889 greeting and security type advertisement on TCP 5900
- **Zero-Taint Declaration**: Confirmed zero reference to any AGPL/GPL source code (including `iShareScreen` or GPL VNC/ARD codebases).

## 2. Transport & Port Binding
- **Protocol**: TCP
- **Default Port**: `5900`
- **Byte Order**: Network Byte Order (Big-Endian) unless explicitly noted.

## 3. Wire Frame Layout

### 3.1 Protocol Version Greeting
1. Server -> Client (12 bytes ASCII): `RFB 003.889\n` (`0x52 0x46 0x42 0x20 0x30 0x30 0x33 0x2e 0x38 0x38 0x39 0x0a`)
2. Client -> Server (12 bytes ASCII): `RFB 003.889\n` (acknowledges compatible 3.889 capability envelope).

### 3.2 Security Type Advertisement & Selection
1. Server -> Client:
   - `count` (`u8`, `>= 1`)
   - `types[count]` (`[u8; count]`): includes `33` (`ArdSrpMutual33`) and/or `36` (`ArdDhKeyExchange36`).
2. Client -> Server:
   - `selected_type` (`u8`): `33` or `36`.

### 3.3 Clean-Room Ephemeral Key Exchange & AEAD Credential Proof
To support clean-room session bootstrap for both native macOS endpoints and Sillicon Host Servers:
1. **Server Ephemeral Public Key (`MsgType 0x01`)**:
   - `magic` (`u16 = 0x534B`), `mech` (`u8`: `33` or `36`), `pubkey_len` (`u16 = 32`), `server_x25519_pub` (`[u8; 32]`), `server_nonce` (`[u8; 16]`).
2. **Client Ephemeral Public Key + Encrypted Credential Proof (`MsgType 0x02`)**:
   - `magic` (`u16 = 0x434B`), `pubkey_len` (`u16 = 32`), `client_x25519_pub` (`[u8; 32]`), `client_nonce` (`[u8; 16]`).
   - Shared secret `S = X25519(client_priv, server_pub)`.
   - `PRK = HKDF-SHA256-Extract(salt = server_nonce || client_nonce, ikm = S)`.
   - `handshake_aead_key = HKDF-SHA256-Expand(PRK, "sillicon-hs-aead-v1", 16)`.
   - `srtp_master_key = HKDF-SHA256-Expand(PRK, "sillicon-srtp-key-v1", 16)`.
   - `srtp_master_salt = HKDF-SHA256-Expand(PRK, "sillicon-srtp-salt-v1", 14)`.
   - `quic_session_token = HKDF-SHA256-Expand(PRK, "sillicon-quic-token-v1", 32)`.
   - Client sends `ct_len` (`u16`) + `AES-128-GCM(key=handshake_aead_key, nonce=client_nonce[0..12], aad="sillicon-auth-v1", pt=utf8(username) || 0x00 || utf8(secret))`.
3. **Server Auth Result (`MsgType 0x03`)**:
   - `status` (`u32` BE: `0 = OK`, `1 = AuthFailed`), followed on success by encrypted session confirmation tag (`16` bytes + `16` bytes GCM tag).

## 4. Deterministic State Machine
`Disconnected` -> (TCP connect) -> `AwaitingServerVersion` -> (`RFB 003.889\n`) -> `AwaitingSecurityTypes` -> (`33|36`) -> `ExchangingAuthMaterial` -> (status `0`) -> `NegotiatingVirtualDisplays` (`SPEC-002`) -> `Established`.

## 5. Test Vectors
- Greeting ASCII bytes: `b"RFB 003.889\n"` (`len == 12`).
- HKDF info strings strictly ASCII-encoded without trailing NUL.
