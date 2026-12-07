import Foundation
import SilliconAgentCore

struct AgentBootstrapSnapshot: Codable {
    let host: HostHardwareReport
    let accessibilityTrusted: Bool
    let screenRecordingTrusted: Bool
    let standardWindowCount: Int
    let standardWindows: [DiscoveredStandardWindow]
    let topWindowHitRects: WindowAccessibilitySnapshot?
}

@main
struct SilliconAgentCLI {
    static func main() {
        let args = CommandLine.arguments
        let report = HostEnvironmentProbe.probeCurrentHost()
        let windows = StandardWindowEnumerator.enumerateOnScreenStandardWindows()
        let axTrusted = AccessibilityInspector.isAccessibilityTrusted()
        let scTrusted = DisplayCaptureStreamer.hasScreenRecordingPermission()
        let topAx = windows.first.flatMap {
            AccessibilityInspector.inspectFrontmostOrPid(pid: $0.ownerPid)
        }

        if args.contains("--bridge-stdio") {
            BridgeStdioServer().runLoop()
            return
        }

        if args.contains("--menu-bar") {
            let port: UInt16 = {
                if let idx = args.firstIndex(of: "--port"), idx + 1 < args.count,
                    let p = UInt16(args[idx + 1])
                {
                    return p
                }
                return 5950
            }()
            let pairingCode: String = {
                if let idx = args.firstIndex(of: "--pairing-code"), idx + 1 < args.count {
                    return args[idx + 1]
                }
                return "742-918"
            }()
            let spawnDaemon = !args.contains("--no-spawn-daemon")
            let hostName = Host.current().localizedName ?? ProcessInfo.processInfo.hostName
            MainActor.assumeIsolated {
                MenuBarHostRunner(tcpPort: port, pairingCode: pairingCode, hostName: hostName)
                    .run(spawnDaemonIfStandalone: spawnDaemon)
            }
            return
        }

        if args.contains("--stream-demo-annexb-raw") {
            do {
                let streamer = try DisplayCaptureStreamer(width: 640, height: 360, useHevc: false)
                let frames = streamer.encodeSyntheticHardwareTestFrames(count: 2)
                for sample in frames {
                    var header = Data(capacity: 13)
                    var lenBE = UInt32(sample.annexBData.count).bigEndian
                    var ptsBE = sample.ptsUs.bigEndian
                    withUnsafeBytes(of: &lenBE) { header.append(contentsOf: $0) }
                    withUnsafeBytes(of: &ptsBE) { header.append(contentsOf: $0) }
                    header.append(sample.isKeyframe ? 1 : 0)
                    FileHandle.standardOutput.write(header)
                    FileHandle.standardOutput.write(sample.annexBData)
                }
            } catch {
                fputs("stream-demo-raw error: \(error)\n", stderr)
                exit(1)
            }
            return
        }

        if args.contains("--stream-demo-annexb") {
            do {
                let streamer = try DisplayCaptureStreamer(width: 640, height: 360, useHevc: false)
                let frames = streamer.encodeSyntheticHardwareTestFrames(count: 2)
                let totalBytes = frames.reduce(0) { $0 + $1.annexBData.count }
                print(
                    "{\"frames\":\(frames.count),\"totalBytes\":\(totalBytes),\"keyframes\":\(frames.filter { $0.isKeyframe }.count)}"
                )
            } catch {
                fputs("stream-demo error: \(error)\n", stderr)
                exit(1)
            }
            return
        }

        if args.contains("--json") {
            let snapshot = AgentBootstrapSnapshot(
                host: report,
                accessibilityTrusted: axTrusted,
                screenRecordingTrusted: scTrusted,
                standardWindowCount: windows.count,
                standardWindows: windows,
                topWindowHitRects: topAx
            )
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            if let data = try? encoder.encode(snapshot),
                let text = String(data: data, encoding: .utf8)
            {
                print(text)
            }
            return
        }

        print("=== SilliconAgent Host Daemon ===")
        print("CPU Architecture : \(report.cpuArchitecture)")
        print("macOS Version    : \(report.osVersionString)")
        print("Metal GPU        : \(report.metalDeviceName ?? "<none / headless>")")
        print("Paravirt Reims   : \(report.isParavirtGpu)")
        print("Selected Track   : \(report.selectedTrack.rawValue)")
        print("TCC Accessibility: \(axTrusted) | ScreenCapture: \(scTrusted)")
        print(
            "Canvas Policy    : maxDisplays=\(report.canvasPolicy.maxVirtualDisplays), "
                + "maxRes=\(report.canvasPolicy.maxCanvasWidthPx)x\(report.canvasPolicy.maxCanvasHeightPx), "
                + "maxSlots=\(report.canvasPolicy.maxStandardWindowSlots), "
                + "hevc444=\(report.canvasPolicy.supportsHevc444)"
        )
        print("On-Screen Windows: \(windows.count) standard candidate(s) (layer == 0)")
        for win in windows.prefix(12) {
            let bundle = win.bundleIdentifier ?? "unknown.bundle"
            let b = win.boundsPt
            print(
                String(
                    format: "  - [wid=%u pid=%d] %@ (%@) %.0fx%.0f @ (%.0f, %.0f)",
                    win.windowId,
                    win.ownerPid,
                    win.ownerName,
                    bundle,
                    b.width,
                    b.height,
                    b.x,
                    b.y
                )
            )
        }
    }
}
