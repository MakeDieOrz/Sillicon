# sillicon_ui (`apps/sillicon_ui`)

Cross-platform Flutter interactive layer (`flutter_rust_bridge` v2 + Impeller `TextureRegistry` zero-copy external GPU texture binding).

## Hard Architectural Invariants (M0 Contract)

1. **Zero-Copy External Texture Binding**:
   - Mobile & tablet viewports never copy decoded frames through Dart `Uint8List`.
   - `native-codec` surfaces (`CVPixelBuffer` / `IOSurface` on iOS/macOS, `AHardwareBuffer` / `SurfaceTexture` on Android, `ID3D11Texture2D` on Windows) register directly with Flutter Impeller's external `TextureRegistry`.
2. **iPhone Duo Iron Law (Redline #4)**:
   - **Never check `UIDevice.current.userInterfaceIdiom`** (or Flutter idiom equivalents) to gate multi-window or tablet/desktop chrome.
   - Forward live `MediaQuery` size, horizontal/vertical size classes, hinge angle, and iOS 27 `reservedRegions` directly into `sillicon-wm::ViewportCoordinator` (`80ms` fold/unfold debounce, `90°..=130°` Laptop Clamshell Split Mode with bottom haptic virtual Mac trackpad + modifier bar, and `16pt` perimeter host gesture guard ring).
