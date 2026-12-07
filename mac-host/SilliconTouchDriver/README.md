# SilliconTouchDriver (`mac-host/SilliconTouchDriver`)

Optional **DriverKit / HIDDriverKit** system extension targeting **macOS 27 (Golden Gate SDK, Xcode 27.1+)**.

## Architectural Role (Tier 1 of 3-Tier Touch Stack)

- Registers a virtual multi-touch digitizer (`UsagePage = 0x0D` Digitizers, `Usage = 0x04` Touch Screen, 10 contacts max, 82-byte HID input report defined in `include/SilliconTouchWire.h`) fed by `SilliconAgent` over `IOUserClient` (`IOConnectCallStructMethod` selector `0`) from `sillicon-bus` `P0::MultiTouchFrame`.
- **Native macOS 27 Wakeup**: Presence of an active `0x0D/0x04` touch digitizer natively unlocks macOS 27's `36pt` touch hit-targets, dynamic window traffic-light expansion, and touch-friendly menu bar spacing.
- **Graceful Fallback**: When `SilliconTouchDriver` is not installed or System Extension approval is declined (e.g., restricted enterprise host, ad-hoc local builds without Apple DriverKit provisioning, or Docker container), `SilliconAgent` (`TouchInputDispatcher.swift`) transparently falls back to **Tier 2** (`CGEvent` pixel-level gesture synthesis: tap, `0ms` two-finger scroll, `150ms` hold-drag, `400ms` secondary click) and **Tier 3** (tablet pressure/tilt passthrough).

## Building the `.dext` Bundle

```bash
chmod +x mac-host/SilliconTouchDriver/build-dext.sh
./mac-host/SilliconTouchDriver/build-dext.sh
```

Output bundle: `dist/driverkit/io.github.makedieorz.sillicon.touchdriver.dext`.

> **Signing Note**: Compiling and verifying the `.dext` binary requires only Xcode 27.2 (`DriverKit 27.2`). Loading a `.dext` at runtime via `OSSystemExtensionManager` on a Mac additionally requires Apple-issued `com.apple.developer.driverkit` + `com.apple.developer.driverkit.family.hid.device` entitlements in a Developer ID / Development provisioning profile (see `SilliconTouchDriver.entitlements`).
