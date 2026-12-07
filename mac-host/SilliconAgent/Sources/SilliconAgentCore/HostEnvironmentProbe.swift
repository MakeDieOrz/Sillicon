import Darwin
import Foundation
import Metal
import VideoToolbox

/// Host execution pipeline selected by `SilliconAgent` hardware probing.
public enum HostExecutionTrack: String, Codable, Sendable, Equatable {
    /// Track A: Genuine `arm64` Apple Silicon Mac -> zero-overhead native `screensharingd`
    /// with 1~2x 4K virtual displays (`HEVC RExt 4:4:4` capable).
    case trackAAppleSiliconNative = "track_a_apple_silicon_native"

    /// Track B-HW: `x86_64` Hackintosh or KVM VFIO GPU passthrough -> `CGVirtualDisplay` +
    /// `ScreenCaptureKit` zero-copy `IOSurface` + hardware `VideoToolbox` 4:2:0 encode.
    case trackBHardwareVideoToolbox = "track_b_x86_hardware_videotoolbox"

    /// Track B-Paravirt: Reims `Paravirt` vGPU / Docker (`dockur/macos`) / headless VM ->
    /// locked to single 1080p/1440p canvas, max 4 slots, `libx264 (ultrafast + zerolatency)`.
    case trackBParavirtSoftwareX264 = "track_b_paravirt_software_x264"
}

public struct CanvasPolicy: Codable, Sendable, Equatable {
    public let maxVirtualDisplays: Int
    public let maxCanvasWidthPx: Int
    public let maxCanvasHeightPx: Int
    public let maxStandardWindowSlots: Int
    public let supportsHevc444: Bool

    public init(
        maxVirtualDisplays: Int,
        maxCanvasWidthPx: Int,
        maxCanvasHeightPx: Int,
        maxStandardWindowSlots: Int,
        supportsHevc444: Bool
    ) {
        self.maxVirtualDisplays = maxVirtualDisplays
        self.maxCanvasWidthPx = maxCanvasWidthPx
        self.maxCanvasHeightPx = maxCanvasHeightPx
        self.maxStandardWindowSlots = maxStandardWindowSlots
        self.supportsHevc444 = supportsHevc444
    }
}

public struct HostHardwareReport: Codable, Sendable, Equatable {
    public let cpuArchitecture: String
    public let osVersionString: String
    public let metalDeviceName: String?
    public let metalIsLowPower: Bool
    public let metalIsHeadless: Bool
    public let isParavirtGpu: Bool
    public let hardwareHevcEncodeSupported: Bool
    public let selectedTrack: HostExecutionTrack
    public let canvasPolicy: CanvasPolicy
}

public enum HostEnvironmentProbe {
    /// Classifies raw hardware descriptors into Track A / Track B-HW / Track B-Paravirt.
    /// Extracted as a pure function so unit tests can deterministically verify every branch.
    public static func classify(
        cpuArch: String,
        osVersionString: String,
        metalDeviceName: String?,
        metalIsLowPower: Bool,
        metalIsHeadless: Bool,
        hardwareHevcSupported: Bool
    ) -> HostHardwareReport {
        let normalizedGpu = (metalDeviceName ?? "").lowercased()
        let isParavirt =
            metalDeviceName == nil
            || normalizedGpu.contains("paravirt")
            || normalizedGpu.contains("reims")
            || normalizedGpu.contains("llvmpipe")
            || normalizedGpu.contains("vmware")
            || normalizedGpu.contains("qemu")

        let track: HostExecutionTrack
        let policy: CanvasPolicy

        if isParavirt {
            track = .trackBParavirtSoftwareX264
            policy = CanvasPolicy(
                maxVirtualDisplays: 1,
                maxCanvasWidthPx: 2560,
                maxCanvasHeightPx: 1440,
                maxStandardWindowSlots: 4,
                supportsHevc444: false
            )
        } else if cpuArch == "arm64" {
            track = .trackAAppleSiliconNative
            policy = CanvasPolicy(
                maxVirtualDisplays: 2,
                maxCanvasWidthPx: 3840,
                maxCanvasHeightPx: 2160,
                maxStandardWindowSlots: 8,
                supportsHevc444: true
            )
        } else {
            track = .trackBHardwareVideoToolbox
            policy = CanvasPolicy(
                maxVirtualDisplays: 2,
                maxCanvasWidthPx: 3840,
                maxCanvasHeightPx: 2160,
                maxStandardWindowSlots: 8,
                supportsHevc444: false
            )
        }

        return HostHardwareReport(
            cpuArchitecture: cpuArch,
            osVersionString: osVersionString,
            metalDeviceName: metalDeviceName,
            metalIsLowPower: metalIsLowPower,
            metalIsHeadless: metalIsHeadless,
            isParavirtGpu: isParavirt,
            hardwareHevcEncodeSupported: hardwareHevcSupported,
            selectedTrack: track,
            canvasPolicy: policy
        )
    }

    /// Probes the live macOS host machine (`uname` + `MTLCreateSystemDefaultDevice()`).
    public static func probeCurrentHost() -> HostHardwareReport {
        let cpuArch = currentMachineArchitecture()
        let osVersion = ProcessInfo.processInfo.operatingSystemVersionString
        let mtlDevice = MTLCreateSystemDefaultDevice()
        let hwHevc = VTIsHardwareDecodeSupported(kCMVideoCodecType_HEVC)

        return classify(
            cpuArch: cpuArch,
            osVersionString: osVersion,
            metalDeviceName: mtlDevice?.name,
            metalIsLowPower: mtlDevice?.isLowPower ?? false,
            metalIsHeadless: mtlDevice?.isHeadless ?? false,
            hardwareHevcSupported: hwHevc
        )
    }

    private static func currentMachineArchitecture() -> String {
        var sysinfo = utsname()
        uname(&sysinfo)
        return withUnsafePointer(to: &sysinfo.machine) { ptr in
            ptr.withMemoryRebound(to: CChar.self, capacity: Int(_SYS_NAMELEN)) {
                String(cString: $0)
            }
        }
    }
}
