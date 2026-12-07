# ARCHITECTURE.md — Sillicon System & Graphics Architecture

> **Project**: `makedieorz/sillicon` — Cross-Platform Coherence-Style Remote macOS Single-App Windowing & OS Fusion Engine

---

## 1. End-to-End Dual-Track System Topology

Sillicon decouples **high-bandwidth zero-copy media transport** (raw UDP/SRTP + hardware VRAM decode) from **multiplexed low-latency OS fusion control** (`quinn` single-connection QUIC bus).

```mermaid
flowchart LR
    subgraph Host["macOS Host (macOS 14 ~ macOS 27 Golden Gate)"]
        Probe["SilliconAgent Host Probe"]
        TrackA["Track A (arm64 Apple Silicon)<br/>Native screensharingd<br/>1~2x 4K Virtual Displays<br/>HEVC 4:4:4 / 4:2:0"]
        TrackB1["Track B-HW (x86_64 + dGPU/iGPU)<br/>CGVirtualDisplay + ScreenCaptureKit<br/>IOSurface -> VideoToolbox 4:2:0"]
        TrackB2["Track B-Paravirt (Reims vGPU / Docker)<br/>1x 1080p/1440p Max 4 Slots<br/>libx264 ultrafast+zerolatency"]
        AgentWM["SilliconAgent Window Tiler<br/>AXUIElement + 52pt HitRects + Menus"]
        Touch["3-Tier Touch Engine<br/>L1: HIDDriverKit 0x0D/0x04<br/>L2: CGEvent Gesture Synth<br/>L3: Hover + Stylus Tilt/Pressure"]

        Probe --> TrackA
        Probe --> TrackB1
        Probe --> TrackB2
    end

    subgraph Wire["Network Transport"]
        MediaUDP["UDP 5900~5902 / Custom RTP<br/>SRTP Video + PT=101 Audio"]
        QuicBus["Single QUIC Connection (sillicon-bus)<br/>P0 Input | P1 WM/UV | P2 Bridge | P3 Bulk"]
    end

    subgraph Client["Cross-Platform Client (Win / macOS / iOS & iPhone Duo / Android)"]
        Proto["sillicon-proto<br/>Clean-Room Handshake + SRTP + Jitter Reassembly"]
        Codec["native-codec (C11 ABI)<br/>NVDEC / OneVPL / D3D11VA / VT / AMediaCodec"]
        VRAM["Shared GPU Texture in VRAM<br/>DXGI Handle | IOSurface MTLTexture | AHardwareBuffer"]
        WM["sillicon-wm<br/>4/8 Slot FSM + Hysteresis + Duo Viewport Coordinator"]
        Shell["sillicon-desktop-shell / sillicon_ui<br/>Per-Window SwapChain + UV Crop Pixel Shader"]
    end

    TrackA --> MediaUDP
    TrackB1 --> MediaUDP
    TrackB2 --> MediaUDP
    AgentWM <--> QuicBus
    QuicBus <--> Touch

    MediaUDP --> Proto --> Codec --> VRAM --> Shell
    QuicBus <--> WM --> Shell
```

---

## 2. Host Dual-Track Adaptive Pipeline (`mac-host/SilliconAgent`)

At startup, `SilliconAgent` inspects `uname` CPU architecture, `sysctl hw.optional.arm64`, and `MTLCreateSystemDefaultDevice()`:

| Track | Detection Signature | Capture & Encode Path | Canvas & Slot Cap | Chroma Format |
| :--- | :--- | :--- | :--- | :--- |
| **Track A** | `arm64` + Apple Family Metal GPU | Zero-overhead handoff to system `screensharingd` over UDP `5901/5902` | 1~2 × `3840×2160` Virtual Displays (`4` HiDPI `@2x` or `8` Std `@1x` slots) | `HEVC RExt 4:4:4` (auto-fallback to `4:2:0` per client capability) |
| **Track B-HW** | `x86_64` + Hardware Metal GPU (AMD Radeon / Intel QuickSync / VFIO) | `CGVirtualDisplay` -> `ScreenCaptureKit` zero-copy `IOSurface` -> `VideoToolbox` HW encode | 1~2 × `3840×2160` Virtual Displays (`4` HiDPI / `8` Std slots) | `HEVC / AVC 4:2:0 (NV12)` |
| **Track B-Paravirt** | `Paravirt` / `Apple Paravirt` (Reims vGPU, `dockur/macos`, headless VM) | `CGVirtualDisplay` -> `ScreenCaptureKit` -> `libx264 (ultrafast + zerolatency)` over custom RTP | **Locked to 1 × `1920×1080` or `2560×1440` canvas, hard max `4` slots** (prevents host Vulkan OOM) | `AVC 4:2:0 (NV12)` |

---

## 3. Codec Capability Matrix & `4:4:4` Blind-Spot Negotiation

During handshake (`sillicon-proto`), client and host intersect capabilities strictly in priority order:

1. **`HEVC RExt 4:4:4 (10-bit / 8-bit)`**: Selected **iff** `host.track == TrackA_AppleSilicon` **AND** `client.gpu_supports_hevc_444 == true` (NVIDIA Turing+ NVDEC, Intel Xe/Arc OneVPL, Apple Silicon/A-series VideoToolbox).
2. **`HEVC Main 4:2:0 (NV12)`**: Selected when client is **Windows AMD RDNA/VCN**, **Android Snapdragon/Dimensity**, or host is **Track B-HW** with HEVC encoder.
3. **`AVC High 4:2:0 (NV12)`**: Selected when host is **Track B-Paravirt (`libx264`)** or legacy client decoder lacks HEVC.

---

## 4. QUIC Multiplexed Control Bus Wire Format (`sillicon-bus`)

All non-AV traffic runs over a **single `quinn` QUIC connection** (ALPN: `sillicon-bus/v1`) to eliminate TCP head-of-line blocking while sharing congestion state and TLS 1.3 0-RTT/1-RTT session keys.

### 4.1 Binary Envelope Header (8 Bytes, Big-Endian)

Every frame sent over a QUIC bidirectional/unidirectional stream or datagram starts with a fixed 8-byte wire header:

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|  Magic (0x53) | Version (0x01)| Prio|Flags(6b)|   MsgType     |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                        PayloadLength (u32)                    |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                        Payload (0..N bytes)                   |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

- **`Magic` (`u8`)**: `0x53` (`'S'`)
- **`Version` (`u8`)**: `0x01`
- **`Prio | Flags` (`u8`)**:
  - Bits `7..6` (`Prio`, 2 bits): `0b00 = P0`, `0b01 = P1`, `0b10 = P2`, `0b11 = P3`
  - Bits `5..0` (`Flags`, 6 bits): `0x01 = COMPRESSED_LZ4`, `0x02 = REQUIRES_ACK`, `0x04 = END_OF_BATCH`
- **`MsgType` (`u8`)**: Scoped opcode within priority class (`0x00..0x3F` P0, `0x40..0x7F` P1, `0x80..0xBF` P2, `0xC0..0xFF` P3)
- **`PayloadLength` (`u32` BE)**: Exact byte length of payload (capped per priority class to prevent memory exhaustion; P3 uses chunked frames <= `64 KiB` per frame).

### 4.2 Four-Tier Priority Stream Partitioning (`P0` ~ `P3`)

| Priority | QUIC Transport Mapping | `sillicon-quinn` Stream Weight | Message Opcodes (`MsgType`) & Semantics |
| :--- | :--- | :--- | :--- |
| **`P0` Realtime Input** | QUIC Unreliable Datagrams (pointer/touch move) + Dedicated Pinned Uni-Stream (key/button transitions, IME, resize) | `255` (Highest, preemptive) | `0x01` Pointer/Mouse Event<br/>`0x02` Key Event (Bundle-ID aware `Ctrl`↔`Cmd` remap)<br/>`0x03` Multi-Touch Frame (L1 Digitizer / L2 Gesture)<br/>`0x04` Stylus Pressure/Tilt Frame<br/>`0x05` IME Caret Rect Sync<br/>`0x06` Throttled 30Hz Window Resize Intent |
| **`P1` Window & Posture State** | Persistent Ordered Bi-Stream #1 | `192` | `0x40` Slot Layout & UV Crop Table Update<br/>`0x41` Overflow Popup / `AXSheet` Layer Delta<br/>`0x42` Top `52pt` Titlebar Interactive Hit-Rect Table<br/>`0x43` On-Demand Lazy Global Menu Tree JSON<br/>`0x44` Foldable Posture & Viewport Geometry Signal |
| **`P2` System Bridge** | Persistent Ordered Bi-Stream #2 | `96` | `0x80` App Catalog & Hi-Res Icon Manifest<br/>`0x81` macOS Notification Penetration Event<br/>`0x82` Clipboard Text / Lazy Image Promise Metadata<br/>`0x83` File Association Open Request |
| **`P3` Bulk Background** | Ephemeral Per-Transfer Bi-Streams (1 stream per file/blob) | `16` (Lowest, background scavenged) | `0xC0` Cross-OS `DragEnter` Streaming Pre-Stage Chunk<br/>`0xC1` Clipboard Original Image Pull Stream<br/>`0xC2` `FSKit` / Loopback Virtual SMB Block I/O |

---

## 5. "HiDPI 4-Slot / Standard 8-Slot" Window State Machine (`sillicon-wm`)

### 5.1 Display & Slot Allocation Rules

1. **Exempt Auxiliary Surfaces (弹窗豁免)**: Context menus, menu-bar dropdowns, tooltips, and `AXSheet` modal sheets attach as child overlays of their owning `AXStandardWindow` and **never consume top-level slots**.
2. **Edge-Pinned Quadrant Isolation (贴靠四角外缘、中间留隔离带)**: On a `3840×2160` virtual display, 4 quadrants (`1888×1048 px` usable per slot in `@2x`/`@1x` grid with a `64 px` central isolation cross-gutter) pin windows to the outer four corners so macOS automatically flips near-edge context menus inward; if any menu still overflows its slot UV rect, the client spawns a transparent non-activating topmost popup (`WS_POPUP | WS_EX_NOACTIVATE | WS_EX_TOPMOST` on Win32 / borderless child `NSWindow` on macOS).
3. **Hysteresis Transitions (按需开屏与迟滞降级防抖)**:
   - `0` windows -> `Idle` (1 virtual display standby).
   - `1..=2` standard windows -> **`SingleDisplayHiDpi`** (`1 × 4K @2x`, up to 2 crisp Retina slots).
   - `3..=4` standard windows -> **`DualDisplayHiDpi`** (`2 × 4K @2x`, up to 4 crisp Retina slots).
   - Opening the **5th** `AXStandardWindow` (`count >= 5`, up to `8`) -> **Demote to `DualDisplayStandard1x`** (`2 × 4K @1x`, 8 × `1080p`-class slots) + emit client HUD toast notification.
   - While in `DualDisplayStandard1x`, closing windows to `4` **stays** in `DualDisplayStandard1x` (hysteresis deadband prevents ping-ponging!). Only when top-level window count drops to **`<= 3`** does the FSM promote back to **`DualDisplayHiDpi`** (for `3`) or **`SingleDisplayHiDpi`** (for `1..=2`).
   - **Track B-Paravirt Override**: Hard-locked to `ParavirtSingleCanvas` (`1 × 1080p/1440p`, max `4` slots); 5th window request returns `SlotExhaustedParavirt` or tab-stacks inside existing app.

```mermaid
stateDiagram-v2
    [*] --> Idle: Host Initialized (0 Windows)
    Idle --> SingleDisplayHiDpi: Open Window (N = 1..2)
    SingleDisplayHiDpi --> Idle: Close Last Window (N = 0)

    SingleDisplayHiDpi --> DualDisplayHiDpi: Open Window (N = 3..4)
    DualDisplayHiDpi --> SingleDisplayHiDpi: Close Window (N <= 2)

    DualDisplayHiDpi --> DualDisplayStandard1x: Open 5th Window (N = 5..8)\n[Emit @1x Demotion Notice]
    DualDisplayStandard1x --> DualDisplayStandard1x: N == 4 (Hysteresis Hold!)
    DualDisplayStandard1x --> DualDisplayHiDpi: Close Window to N == 3\n[Restore @2x HiDPI]
    DualDisplayStandard1x --> SingleDisplayHiDpi: Close Windows to N <= 2\n[Restore @2x HiDPI, Drop Display 2]
```

---

## 6. Native Desktop Borderless Fusion (`sillicon-desktop-shell`)

- **Scheme 2 Unified Chrome**: Preserves macOS native unified toolbar/traffic-lights inside the zero-copy video texture while enabling Windows 11 hardware rounded corners (`DwmSetWindowAttribute(..., DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND)`).
- **`WM_NCHITTEST` Zero-Latency Drag & Win11 Snap Layouts**:
  - `SilliconAgent` continuously inspects the top `52pt` of each macOS window via Accessibility (`AXUIElement`) and sends `P1::TitlebarHitRects` (buttons, tabs, search fields, traffic lights).
  - Client `WM_NCHITTEST` checks local cursor coordinates in `O(k)`:
    - Cursor hits an interactive rect -> returns `HTCLIENT` (forwards click/hover over `P0`).
    - Cursor hits window resize border -> returns `HTLEFT..HTBOTTOMRIGHT` (throttled 30Hz resize intent).
    - Cursor hits blank unified titlebar -> returns `HTCAPTION` -> **0ms local OS window drag + native Windows 11 Snap Layout flyout**.
- **Per-App Identity & Lifecycle**: Distinct `AppUserModelID` + `.ico` converted from macOS bundle icon per `HWND`; fake-minimize keepalive preserves GPU swapchain & remote slot streaming state when minimized to taskbar.

---

## 7. Mobile, Tablet, iPhone Duo & macOS 27 Touch Architecture

### 7.1 Viewport & Foldable Posture Coordinator (`sillicon-wm::viewport`)
- **No `idiom` Gating**: Decisions inspect `(viewport_pt, size_class_h, size_class_v, hinge_posture, hinge_angle_deg, safe_area, reserved_regions)`.
- **iPhone Duo (`userInterfaceIdiom == .phone`)**:
  - **Outer Cover (`466 × 678 pt`)**: Compact single-window viewport; emits `AX` sidebar auto-collapse hint to macOS app.
  - **Unfolded Inner (`951 × 669 pt @3x`, `.regular × .regular`)**: Supports Full-Canvas Single Window, Dual-Slot Side-by-Side, and iOS 27 Split View. During fold/unfold transition, local client scales existing GPU texture proportionally to stay alive with zero stream teardown, arming an **80ms debounce timer** before sending `P1::PostureSignal` for lossless remote re-layout.
  - **Half-Folded Hover (`90° <= angle <= 130°`)**: Enters **Laptop Clamshell Split Mode**: top half above `reservedRegions` hinge crease renders the macOS window; bottom half renders haptic full-size virtual Mac trackpad + modifier strip (`Cmd`, `Opt`, `Ctrl`, `Shift`, `Fn`, `Esc`).
- **Phones (Slab)**: Landscape guarantees `>= 840pt` logical width; Portrait probes remote `AXMinimumSize` to choose **Narrow Direct Fit** vs **Height-Fit + Horizontal Panning**.
- **Tablets (iPad Stage Manager / Android Freeform)**: `@2x` 1:1 point-accurate Safe Area derivation per `UIScene` / freeform window.

### 7.2 macOS 27 Three-Tier Touch Compatibility
- **16pt Host Gesture Guard Ring**: Client reserves a `16pt` perimeter inset so host iOS/Android system edge-back/home swipes never misfire remote clicks.
- **Tier 1 (`SilliconTouchDriver` HIDDriverKit)**: Optional `0x0D / 0x04` multi-touch digitizer report descriptor natively triggers macOS 27 Golden Gate `36pt` touch targets and dynamic traffic-light / menu-item expansion.
- **Tier 2 (Driverless `CGEvent` Gesture Synthesis)**: Distinguishes immediate tap, zero-delay pixel scroll, `150ms` hold-to-drag, and `400ms` long-press secondary click.
- **Tier 3 (Precision Hover & Stylus)**: Virtual trackpad relative cursor hover + Apple Pencil / S-Pen pressure (`0.0..=1.0`), altitude, and azimuth passthrough.

---

## 8. Multi-Window Console UI & Distribution (`sillicon-console`)

- **Four-Window Detached Console (`eframe`/`egui` + `wgpu` Metal/DX12)**:
  1. `Sillicon Studio Hub` (Main Window): Host profiles (including 1-click Local Loopback), AuthType `33`/`36`, codec/track status, live Mac window cards, `Open Native Seamless Window`, `Fake-Minimize Keepalive`, and `@2x`/`@1x` hysteresis notifications.
  2. `Slot & UV Topology Inspector` (Detached `ViewportId` OS Window): Dual-4K virtual display map (`64px` isolation gutter), `52pt` `WM_NCHITTEST` interactive hit-rect overlay, overflow popup view, and interactive iPhone Duo posture lab (`80ms` debounce, zero `userInterfaceIdiom`).
  3. `QUIC P0~P3 & Zero-Copy VRAM Monitor` (Detached `ViewportId` OS Window): Live frame-time sparkline, `0 B` CPU readback audit badge, SRTP/NACK stats, and filterable QUIC wire log.
  4. `Host Daemon & Input Fusion Policy` (Detached `ViewportId` OS Window): `SilliconAgent` TCC inspection, per-Bundle-ID `Ctrl`↔`Cmd` rules, macOS 27 3-Tier Touch policy, and Clipboard/SMB toggles.
- **Distribution Pipeline (`scripts/package-macos.sh`, `scripts/package-windows.sh`)**:
  - **macOS**: Universal 2 (`arm64` + `x86_64`) `Sillicon.app` bundle -> `.dmg` + `.pkg` installer.
  - **Windows**: `x86_64-pc-windows-gnu` GUI `Sillicon.exe` (embedded Per-Monitor V2 DPI manifest + multi-res `.ico`) + `sillicon-cli.exe` + PowerShell Start Menu installer -> `.zip`.

