# SPEC-002: Clean-Room Dynamic Virtual Display & Codec Capability Negotiation

## 1. Clean-Room Provenance Attestation
- **Author(s)**: Sillicon Core Architecture Team (`makedieorz/sillicon`)
- **Date**: 2026-11-25
- **Primary Sources**:
  - [x] Official Vendor Documentation: Apple `CoreGraphics` (`CGVirtualDisplay`), `VideoToolbox`, Microsoft DXGI / Direct3D 11 Video Profiles, Android NDK `AMediaCodec`
  - [x] First-Party Black-Box Capture: Observed post-auth capability & display geometry negotiation envelope
- **Zero-Taint Declaration**: Confirmed zero reference to any AGPL/GPL source code.

## 2. Transport & Port Binding
- **Protocol**: Encrypted TCP control continuation inside `SPEC-001` handshake (`NegotiatingVirtualDisplays` phase), followed by `sillicon-bus` QUIC `P1` updates.
- **Byte Order**: Network Byte Order (Big-Endian).

## 3. Wire Frame Layout

All frames during `NegotiatingVirtualDisplays` are AEAD-sealed (`AES-128-GCM` using `handshake_aead_key` with monotonic `u64` sequence nonce) wrapping JSON/binary capability records:

1. **Host Advertisement (`HostCapabilities`, `0x10`)**:
   - `track`: `AppleSiliconNative` | `X86HardwareVideoToolbox` | `ParavirtSoftwareX264`
   - `supports_hevc_444`: `bool`
   - `supports_hevc_420`: `bool`
   - `supports_avc_420`: `bool`
   - `max_virtual_displays`: `u8` (`1` for Paravirt, `1..=2` otherwise)
2. **Client Advertisement (`ClientCapabilities`, `0x11`)**:
   - `platform`: `Windows` | `MacOs` | `IosOrIpadOs` | `Android`
   - `gpu_vendor`: `Apple` | `Nvidia` | `Intel` | `Amd` | `Qualcomm` | `MediaTek` | `Unknown`
   - `supports_avc_420_hw`, `supports_hevc_420_hw`, `supports_hevc_444_8bit_hw`, `supports_hevc_444_10bit_hw`: `bool`
   - `max_displays`: `u8`
3. **Committed Media Profile (`CommittedProfile`, `0x12`)**:
   - Deterministic intersection per Hard Redline #3:
     - `HEVC RExt 4:4:4` selected **only** if `host.track == AppleSiliconNative` AND `client` is neither `Android` nor `Windows + AMD`.
     - Otherwise falls back to `HEVC Main 4:2:0 (NV12)` or `AVC High 4:2:0 (NV12)` (mandatory for `ParavirtSoftwareX264`).
   - `audio_pt`: `101` (`AAC-ELD-SBR`)
   - `udp_ports`: audio `5900`, display0 `5901`, display1 `5902`.

## 4. Deterministic State Machine
- `NegotiatingVirtualDisplays` -> Host sends `HostCapabilities` -> Client sends `ClientCapabilities` -> Host computes & returns `CommittedProfile` -> both sides transition to `Established` and bind SRTP UDP sockets + `sillicon-bus` QUIC session.

## 5. Test Vectors
- `AppleSiliconNative` + `Windows/Nvidia (4:4:4 10-bit)` -> `HevcRext444_10Bit`, `max_virtual_displays = 2`.
- `AppleSiliconNative` + `Windows/Amd` -> `HevcMain420Nv12` (blind-spot override).
- `ParavirtSoftwareX264` + any client -> `AvcHigh420Nv12`, `max_virtual_displays = 1`, `paravirt_single_canvas_lock = true`.
