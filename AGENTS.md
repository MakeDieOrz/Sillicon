# AGENTS.md — Persistent Engineering Contract for `makedieorz/sillicon`

> *"Fresh Apple Silicon, served right on your Windowsill."*

This file serves as the persistent architectural anchor and compliance contract for all human contributors and AI coding agents working in `makedieorz/sillicon`. **Read this file completely before modifying any crate, C11 codec unit, Swift daemon, or UI package.**

---

## 1. Non-Negotiable Engineering & Legal Redlines (四大工程与合规死线)

### Redline 1: 100% Clean-Room Protocol Implementation (100% 净室协议实现)
- **Zero AGPL/GPL Contamination**: Strictly prohibit copying, translating, paraphrasing, or referencing any third-party `AGPL-3.0` / `GPLv3` source code. In particular, **never inspect, mirror, or borrow structure, state names, or constants from `iShareScreen` (Python) or any GPL VNC/ARD implementation**.
- **Spec-Driven Design Only**: All network handshakes (`TCP 5900`), authentication (`ARD AuthType 33/36`), dynamic virtual display negotiation, and media transport (`UDP 5900~5902` SRTP/RTP) must be independently implemented in Rust + C11 strictly from documented wire captures and black-box state machines recorded under `docs/cleanroom-spec/`.
- **Patent-Clean Audio Decoding (`PT=101` AAC-ELD-SBR)**:
  - **macOS / iOS**: Invoke Apple system `AudioToolbox` directly.
  - **Windows / Android**: Dynamically load compliant OS/licensed decoders via the pluggable C11 ABI (`sillicon_audio_decoder_vtable_t` in `native-codec/include/sillicon_codec.h`). **Never statically bundle patent-encumbered third-party AAC-ELD source code.**

### Redline 2: Zero-Copy VRAM Pipeline (GPU 显存零拷贝)
- Decoded video frames **must remain resident in GPU VRAM / unified graphics memory** from hardware decoder output through swapchain presentation:
  - **Windows**: NVDEC / Intel OneVPL / D3D11VA -> `ID3D11Texture2D` exported via `IDXGIResource1::CreateSharedHandle` (`HANDLE`).
  - **macOS / iOS**: `VTDecompressionSession` -> `CVPixelBufferRef` backed by `IOSurfaceRef` (`IOSurfaceID`) mapped directly to `id<MTLTexture>`.
  - **Android**: NDK `AMediaCodec` -> `ANativeWindow` / `AImageReader` (`AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE`) -> `AHardwareBuffer*` -> Vulkan / OpenGL ES external texture.
- Multi-window splitting **must** be performed exclusively by sampling the shared full-display GPU texture using an ultra-lightweight UV rectangle crop pixel/fragment shader on each window's independent SwapChain.
- **Strictly Prohibited**: Any `GPU -> CPU` system RAM pixel readback (`Map`, `glReadPixels`, `CVPixelBufferLockBaseAddress` for frame copy, `memcpy` of RGBA/NV12 planes) on the hot rendering path.

### Redline 3: Automatic Hardware Codec Capability Negotiation (绕开 4:4:4 硬件盲区)
- **Full-Fidelity Chroma (`HEVC RExt 4:4:4`)**: Enabled by default **only** when the host is genuine `arm64` Apple Silicon **and** the client GPU explicitly supports hardware 4:4:4 decode (NVIDIA NVDEC Turing+, Intel Arc/Xe OneVPL on Windows, or Apple Silicon macOS / iOS VideoToolbox).
- **Mandatory `4:2:0 (NV12)` Hardware Fallback**: Automatically negotiate down to universally hardware-accelerated `HEVC 4:2:0` or `AVC/H.264 4:2:0 (NV12)` when **any** of the following is detected:
  1. Client runs an **AMD consumer GPU on Windows** (RDNA/VCN lacks hardware HEVC 4:4:4 decode).
  2. Client is an **Android device** (Snapdragon / Dimensity `MediaCodec` lacks hardware 4:4:4).
  3. Host is running **Track B** (`x86_64` Hackintosh, KVM VFIO GPU passthrough, or Docker `dockur/macos` / `Paravirt` Reims vGPU).

### Redline 4: Apple Toolchain Baseline & iPhone Duo Foldable Law (Xcode 27.1+ 与 iPhone Duo 铁律)
- **SDK Baseline**: Lock Apple platform toolchains to **Xcode 27.1+ (iOS 27.1/27.2 SDK, macOS 27 Golden Gate SDK)** while preserving runtime backward compatibility on `mac-host` (`macOS 14 Sonoma` through `macOS 27`).
- **iPhone Duo Iron Law**:
  - iPhone Duo unfolded inner display (`951 × 669 pt @3x`) reports `.regular` for both horizontal and vertical Size Classes, **yet `UIDevice.current.userInterfaceIdiom` still returns `.phone` (NOT `.pad`)**.
  - **Strictly prohibit gating large-screen, multi-pane, or desktop-class window layouts on `userInterfaceIdiom` anywhere in Swift, Rust (`sillicon-wm`), or Flutter (`sillicon_ui`)**.
  - All adaptive layout and slot decisions must be driven strictly by **live viewport geometry (`width_pt × height_pt`), horizontal/vertical Size Classes, hinge posture angle (`Flat` / `HalfFolded 90°~130°` / `OuterCompact`), and `reservedRegions` / Safe Area insets**.

---

## 2. Monorepo Module Boundaries & Ownership

| Path | Language | Responsibility & Strict Boundary |
| :--- | :--- | :--- |
| `docs/cleanroom-spec/` | Markdown | Clean-room wire specifications, state machines, black-box packet captures. No GPL code snippets. |
| `native-codec/` | C11 / ObjC / Rust FFI | Ultra-thin zero-copy hardware video decode & pluggable audio C ABI (`sillicon_codec.h`). Zero windowing or networking logic. |
| `crates/sillicon-proto` | Rust | Clean-room `TCP 5900` handshake, capability matrix & `4:4:4` vs `4:2:0` negotiation, `UDP 5900~5902` SRTP decrypt & RTP jitter/loss NACK/FEC reassembly. |
| `crates/sillicon-bus` | Rust | Single-connection `quinn` QUIC multiplexed control plane partitioned into `P0` (realtime input), `P1` (window/UV/posture), `P2` (system bridge), and `P3` (bulk file/SMB/clipboard stream). |
| `crates/sillicon-wm` | Rust | Pure deterministic state machine: HiDPI 4-slot / Standard 8-slot allocation with hysteresis (`>=5` demote `@1x`, `<=3` promote `@2x`), popup exemption, 80ms foldable posture debounce, iPhone Duo / mobile viewport coordinator. |
| `crates/sillicon-desktop-shell` | Rust | Native borderless multi-window engine (`Win32 HWND + D3D11 + DWMWCP_ROUND + WM_NCHITTEST` / `macOS NSWindow + CAMetalLayer`), UV crop swapchain binding, overflow popup layers, IME & taskbar `AppUserModelID` integration. |
| `crates/sillicon-console` | Rust (`eframe`/`egui` + `wgpu`) | Multi-Window Console UI (`Sillicon Studio Hub` + detached OS viewports for `Slot & UV Topology Inspector`, `QUIC P0~P3 & Zero-Copy VRAM Monitor`, `Host Daemon & Input Fusion Policy`), seamless shell launcher, and `sillicon-cli` diagnostic companion. |
| `mac-host/SilliconAgent` | Swift 6 | Host daemon: hardware track probing (`arm64` Track A `screensharingd` vs `x86_64` / `Paravirt` Track B `CGVirtualDisplay` + `ScreenCaptureKit`), `AXUIElement`/`CGWindowList` slot tiling, `52pt` titlebar hit-test rect extraction, lazy menu bar serialization. |
| `mac-host/SilliconTouchDriver` | C++ / Swift (DriverKit) | Optional `HIDDriverKit` virtual multi-touch digitizer (`UsagePage 0x0D, Usage 0x04`) waking native macOS 27 `36pt` touch hit targets and dynamic traffic-light zoom. |
| `apps/sillicon_ui` | Flutter / Dart + FRB v2 | Cross-platform connection manager, mobile/tablet/iPhone Duo host shell, Laptop half-fold virtual Mac trackpad + modifier bar, Impeller external GPU texture presentation. |

---

## 3. Coding & Verification Discipline

1. **Dual-License Readiness**: Keep all first-party files clean under `Apache-2.0 OR LicenseRef-Sillicon-Commercial`. Verify dependency licenses (`MIT`, `Apache-2.0`, `BSD-3-Clause`, `ISC`, `MPL-2.0` where compatible) before adding crates to `Cargo.toml`.
2. **Unsafe Code Hygiene**: Every `unsafe` block in Rust (`native-codec` FFI, Win32/Metal handle wrapping) must carry a `// SAFETY:` comment proving pointer validity, thread affinity, and GPU resource lifetime invariants.
3. **Pre-Commit Checks**:
   - Rust workspace: `cargo check --workspace --all-targets && cargo test --workspace`
   - macOS Host Agent: `swift build --package-path mac-host/SilliconAgent`
   - Never leave broken compilation across crate boundaries at the end of a milestone.
