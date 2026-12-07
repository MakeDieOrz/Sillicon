import CoreGraphics
import Foundation
import Testing
@testable import SilliconAgentCore

@Suite("SilliconAgent Core & Media Pipeline")
struct SilliconAgentTests {
    @Test("Selects Track A with HEVC 4:4:4 for arm64 Apple Silicon")
    func classifiesAppleSiliconAsTrackA() {
        let report = HostEnvironmentProbe.classify(
            cpuArch: "arm64",
            osVersionString: "Version 27.2",
            metalDeviceName: "Apple M4 Max",
            metalIsLowPower: false,
            metalIsHeadless: false,
            hardwareHevcSupported: true
        )
        #expect(report.selectedTrack == .trackAAppleSiliconNative)
        #expect(report.isParavirtGpu == false)
        #expect(report.canvasPolicy.supportsHevc444 == true)
        #expect(report.canvasPolicy.maxVirtualDisplays == 2)
        #expect(report.canvasPolicy.maxStandardWindowSlots == 8)
    }

    @Test("Selects Track B-HW 4:2:0 for x86_64 AMD Radeon VFIO / Hackintosh")
    func classifiesX86RadeonAsTrackBHardware() {
        let report = HostEnvironmentProbe.classify(
            cpuArch: "x86_64",
            osVersionString: "Version 15.4",
            metalDeviceName: "AMD Radeon RX 6800 XT",
            metalIsLowPower: false,
            metalIsHeadless: false,
            hardwareHevcSupported: true
        )
        #expect(report.selectedTrack == .trackBHardwareVideoToolbox)
        #expect(report.canvasPolicy.supportsHevc444 == false)
        #expect(report.canvasPolicy.maxVirtualDisplays == 2)
    }

    @Test("Locks Apple Paravirt (Reims vGPU / Docker) to single 1440p canvas & 4 slots")
    func classifiesParavirtAsSingleCanvasX264() {
        let report = HostEnvironmentProbe.classify(
            cpuArch: "arm64",
            osVersionString: "Version 27.0",
            metalDeviceName: "Apple Paravirt Device",
            metalIsLowPower: true,
            metalIsHeadless: false,
            hardwareHevcSupported: false
        )
        #expect(report.selectedTrack == .trackBParavirtSoftwareX264)
        #expect(report.isParavirtGpu == true)
        #expect(report.canvasPolicy.maxVirtualDisplays == 1)
        #expect(report.canvasPolicy.maxStandardWindowSlots == 4)
        #expect(report.canvasPolicy.supportsHevc444 == false)
    }

    @Test("Remaps Ctrl to Cmd for GUI apps while preserving Ctrl for terminals")
    func remapsCtrlPerBundleId() {
        let safariFlags = InputInjector.remapCommandModifiers(
            targetBundleId: "com.apple.Safari",
            ctrlPressed: true,
            cmdPressed: false
        )
        #expect(safariFlags.contains(.maskCommand))
        #expect(!safariFlags.contains(.maskControl))

        let termFlags = InputInjector.remapCommandModifiers(
            targetBundleId: "com.apple.Terminal",
            ctrlPressed: true,
            cmdPressed: false
        )
        #expect(termFlags.contains(.maskControl))
        #expect(!termFlags.contains(.maskCommand))
    }

    @Test("Encodes synthetic IOSurface frames via VideoToolbox hardware H264")
    func encodesSyntheticVtAnnexBFrames() throws {
        let streamer = try DisplayCaptureStreamer(width: 640, height: 360, useHevc: false)
        let samples = streamer.encodeSyntheticHardwareTestFrames(count: 2)
        #expect(samples.count == 2)
        #expect(samples.first?.isKeyframe == true)
        #expect((samples.first?.annexBData.count ?? 0) > 100)
        #expect(samples.first?.widthPx == 640)
        #expect(samples.first?.heightPx == 360)
    }

    @Test("Maps USB HID usage codes cleanly to macOS virtual CGKeyCode")
    func mapsHidUsageToCgKeyCode() {
        #expect(InputInjector.cgKeyCode(forHidUsage: 0x04) == 0x00) // 'A'
        #expect(InputInjector.cgKeyCode(forHidUsage: 0x28) == 0x24) // Return
        #expect(InputInjector.cgKeyCode(forHidUsage: 0x29) == 0x35) // Escape
        #expect(InputInjector.cgKeyCode(forHidUsage: 0x3A) == 0x7A) // F1
        #expect(InputInjector.cgKeyCode(forHidUsage: 0x45) == 0x6F) // F12
        #expect(InputInjector.cgKeyCode(forHidUsage: 0x4A) == 0x73) // Home
        #expect(InputInjector.cgKeyCode(forHidUsage: 0x4B) == 0x74) // Page Up
        #expect(InputInjector.cgKeyCode(forHidUsage: 0x4D) == 0x77) // End
        #expect(InputInjector.cgKeyCode(forHidUsage: 0x4E) == 0x79) // Page Down
        #expect(InputInjector.cgKeyCode(forHidUsage: 0x4F) == 0x7C) // Right Arrow
        #expect(InputInjector.cgKeyCode(forHidUsage: 0xE4) == 0x3E) // Right Ctrl
        #expect(InputInjector.cgKeyCode(forHidUsage: 0xE5) == 0x3C) // Right Shift
        #expect(InputInjector.cgKeyCode(forHidUsage: 0xE6) == 0x3D) // Right Alt
        #expect(InputInjector.cgKeyCode(forHidUsage: 0xE7) == 0x36) // Right Cmd
        #expect(InputInjector.cgKeyCode(forHidUsage: 0xFFFF) == nil)
    }

    @Test("Composes combined Shift+Alt+Ctrl->Cmd flags for GUI vs Terminal apps")
    func composesCombinedModifierFlags() {
        let safari = InputInjector.composeModifierFlags(
            targetBundleId: "com.apple.Safari",
            ctrlPressed: true,
            shiftPressed: true,
            altPressed: true,
            metaPressed: false,
            remapCtrlToCmd: true
        )
        #expect(safari.contains(.maskCommand))
        #expect(safari.contains(.maskShift))
        #expect(safari.contains(.maskAlternate))
        #expect(!safari.contains(.maskControl))

        let terminal = InputInjector.composeModifierFlags(
            targetBundleId: "com.apple.Terminal",
            ctrlPressed: true,
            shiftPressed: false,
            altPressed: true,
            metaPressed: false,
            remapCtrlToCmd: true
        )
        #expect(terminal.contains(.maskControl))
        #expect(terminal.contains(.maskAlternate))
        #expect(!terminal.contains(.maskCommand))
    }

    @Test("Advances double/triple click count and resets on distance, timeout, or button switch")
    func computesClickCountAccurately() {
        let t0: UInt64 = 1_000_000_000
        let p0 = CGPoint(x: 200, y: 300)
        let c1 = InputInjector.nextClickCount(
            prevCount: 1, prevTimeNs: 0, prevPoint: .zero, prevButton: 1,
            nowNs: t0, point: p0, button: 1, intervalSec: 0.5)
        #expect(c1 == 1)

        // Second click 180ms later within 3pt -> double click (2)
        let c2 = InputInjector.nextClickCount(
            prevCount: c1, prevTimeNs: t0, prevPoint: p0, prevButton: 1,
            nowNs: t0 + 180_000_000, point: CGPoint(x: 202, y: 301), button: 1, intervalSec: 0.5)
        #expect(c2 == 2)

        // Third click 150ms later -> triple click (3)
        let c3 = InputInjector.nextClickCount(
            prevCount: c2, prevTimeNs: t0 + 180_000_000, prevPoint: CGPoint(x: 202, y: 301), prevButton: 1,
            nowNs: t0 + 330_000_000, point: CGPoint(x: 203, y: 302), button: 1, intervalSec: 0.5)
        #expect(c3 == 3)

        // Too far away -> resets to 1
        let cFar = InputInjector.nextClickCount(
            prevCount: c2, prevTimeNs: t0 + 180_000_000, prevPoint: CGPoint(x: 202, y: 301), prevButton: 1,
            nowNs: t0 + 250_000_000, point: CGPoint(x: 240, y: 301), button: 1, intervalSec: 0.5)
        #expect(cFar == 1)

        // Timed out -> resets to 1
        let cSlow = InputInjector.nextClickCount(
            prevCount: c2, prevTimeNs: t0 + 180_000_000, prevPoint: CGPoint(x: 202, y: 301), prevButton: 1,
            nowNs: t0 + 900_000_000, point: CGPoint(x: 202, y: 301), button: 1, intervalSec: 0.5)
        #expect(cSlow == 1)
    }

    @Test("Encodes synthetic IOSurface frames via VideoToolbox hardware HEVC")
    func encodesSyntheticVtHevcFrames() throws {
        let streamer = try DisplayCaptureStreamer(
            width: 640, height: 360, useHevc: true, use444: true)
        let samples = streamer.encodeSyntheticHardwareTestFrames(count: 2)
        #expect(samples.count == 2)
        #expect(samples.first?.isHevc == true)
        #expect(samples.first?.isKeyframe == true)
        #expect((samples.first?.annexBData.count ?? 0) > 64)
    }

    @Test("Classifies current macOS system cursor shape cleanly")
    func classifiesSystemCursorKind() {
        let kind = InputInjector.currentSystemCursorKind()
        #expect(kind <= 8)
    }

    @Test("Encodes synthetic stereo PCM into AudioToolbox AAC-ELD-SBR packet")
    func encodesSyntheticAudioToolboxAacEldAndPcm() throws {
        let encoder = try AacEldAudioEncoder()
        #expect(!encoder.magicCookie.isEmpty)
        var stereo = [Float](repeating: 0, count: 960 * 2)
        for i in 0..<960 {
            let v = Float(sin(Double(i) * 0.05) * 0.25)
            stereo[i * 2] = v
            stereo[i * 2 + 1] = v
        }
        let encoded = encoder.encodeFrame(interleavedF32: stereo)
        #expect((encoded?.count ?? 0) > 8)
    }

    @Test("Extracts 48x48 RGBA app icon and projects VirtualDisplay UV slot geometry")
    func extractsAppIconRgbaAndProjectsVirtualDisplaySlot() {
        let icon = StandardWindowEnumerator.extractAppIconRgba(
            bundleId: "com.apple.finder", sizePx: 48)
        #expect(icon != nil)
        #expect(icon?.width == 48)
        #expect(icon?.height == 48)
        #expect(icon?.rgba.count == 48 * 48 * 4)

        #expect(VirtualDisplayManager.isRuntimeSupported())
        let rect = VirtualDisplayManager.projectSlotRect(
            displayBounds: CGRect(x: 1920, y: 0, width: 1920, height: 1080),
            uMin: 0.5,
            vMin: 0.0,
            uMax: 1.0,
            vMax: 0.5
        )
        #expect(rect.origin.x == 2880)
        #expect(rect.origin.y == 0)
        #expect(rect.width == 960)
        #expect(rect.height == 540)
    }

    @Test("Encodes DriverKit 82-byte HID touch report and synthesizes Tier 2 gestures")
    func encodesHidTouchReportAndSynthesizesTier2Gestures() {
        let contacts = [
            SilliconTouchContactInput(contactId: 1, xNorm: 0.5, yNorm: 0.25, pressure: 0.8),
            SilliconTouchContactInput(contactId: 2, xNorm: 0.75, yNorm: 0.5, pressure: 0.5),
        ]
        let report = SilliconTouchWireEncoder.encodeHidReport(contacts: contacts)
        #expect(report.count == 82)
        #expect(report[0] == 0x01)
        #expect(report[1] == 0x03) // tip_switch | in_range
        #expect(report[2] == 1) // contactId
        #expect(report[81] == 2) // contact count

        let wire = SilliconTouchWireEncoder.encodeFrameWire(
            windowId: 101,
            timestampNs: 1_000_000,
            contacts: contacts
        )
        #expect(wire.count == 124)

        let synth = TouchGestureSynthesizer()
        let frame = CGRect(x: 100, y: 200, width: 1000, height: 800)

        // Tap (<400ms, minimal drift) -> left click on release
        let cDown = [SilliconTouchContactInput(contactId: 1, xNorm: 0.5, yNorm: 0.5, pressure: 0.7)]
        _ = synth.processFrame(nowMs: 1000, windowFrame: frame, contacts: cDown)
        let tapRelease = synth.processFrame(nowMs: 1120, windowFrame: frame, contacts: [])
        #expect(tapRelease.count == 2)
        if case .mouseDown(let x, let y, let btn) = tapRelease[0] {
            #expect(x == 600 && y == 600 && btn == 1)
        } else {
            Issue.record("Expected mouseDown on tap release")
        }

        // 150ms hold + move -> hold drag
        _ = synth.processFrame(nowMs: 2000, windowFrame: frame, contacts: cDown)
        let cDrag = [SilliconTouchContactInput(contactId: 1, xNorm: 0.55, yNorm: 0.5, pressure: 0.7)]
        let dragActs = synth.processFrame(nowMs: 2180, windowFrame: frame, contacts: cDrag)
        #expect(dragActs.count == 2)
        if case .mouseDown = dragActs[0], case .mouseDrag = dragActs[1] {
        } else {
            Issue.record("Expected holdDrag150ms mouseDown + mouseDrag")
        }
        let dragEnd = synth.processFrame(nowMs: 2260, windowFrame: frame, contacts: [])
        #expect(dragEnd.count == 1)

        // >=400ms stationary hold -> right click
        _ = synth.processFrame(nowMs: 3000, windowFrame: frame, contacts: cDown)
        let longPressActs = synth.processFrame(nowMs: 3420, windowFrame: frame, contacts: cDown)
        #expect(longPressActs.count == 2)
        if case .mouseDown(_, _, let btn) = longPressActs[0] {
            #expect(btn == 2)
        } else {
            Issue.record("Expected right click after 400ms hold")
        }
        _ = synth.processFrame(nowMs: 3450, windowFrame: frame, contacts: [])

        // Two-finger pan -> 0ms immediate pixel scroll
        let twoA = [
            SilliconTouchContactInput(contactId: 1, xNorm: 0.4, yNorm: 0.4, pressure: 0.6),
            SilliconTouchContactInput(contactId: 2, xNorm: 0.6, yNorm: 0.4, pressure: 0.6),
        ]
        let twoB = [
            SilliconTouchContactInput(contactId: 1, xNorm: 0.4, yNorm: 0.45, pressure: 0.6),
            SilliconTouchContactInput(contactId: 2, xNorm: 0.6, yNorm: 0.45, pressure: 0.6),
        ]
        _ = synth.processFrame(nowMs: 4000, windowFrame: frame, contacts: twoA)
        let scrollActs = synth.processFrame(nowMs: 4016, windowFrame: frame, contacts: twoB)
        #expect(scrollActs.count == 1)
        if case .scrollPixel(_, _, _, let dy) = scrollActs[0] {
            #expect(dy > 35.0)
        } else {
            Issue.record("Expected 0ms two-finger scroll")
        }

        // Menu shortcut formatting
        #expect(AccessibilityInspector.formatShortcut(cmdChar: "s", modifiers: 0x01) == "⇧⌘S")
        #expect(AccessibilityInspector.formatShortcut(cmdChar: "n", modifiers: 0) == "⌘N")
    }

    @Test("Formats pairing codes into 3+3 tabular groups and digit-only clipboard strings")
    func formatsPairingCodeThreeByThree() {
        #expect(PairingCodeFormatter.formatThreeByThree("482913") == "482 913")
        #expect(PairingCodeFormatter.formatThreeByThree("742-918") == "742 918")
        #expect(PairingCodeFormatter.formatThreeByThree(" 482  913 ") == "482 913")
        #expect(PairingCodeFormatter.formatThreeByThree("12345") == "123 45")
        #expect(PairingCodeFormatter.formatThreeByThree("789") == "789")
        #expect(PairingCodeFormatter.formatThreeByThree(" custom ") == "custom")

        #expect(PairingCodeFormatter.clipboardString("742-918") == "742918")
        #expect(PairingCodeFormatter.clipboardString("482 913") == "482913")
        #expect(PairingCodeFormatter.clipboardString(" custom ") == "custom")
    }

    @Test("Tracks MenuBar host state formatting and sharing/client transitions")
    @MainActor
    func tracksMenuBarHostStateTransitions() {
        let runner = MenuBarHostRunner(
            tcpPort: 5950,
            pairingCode: "482-913",
            hostName: "Mac mini"
        )
        let state = runner.state

        #expect(MenuBarPopoverMetrics.popoverWidth == 300)
        #expect(state.isSharingEnabled == true)
        #expect(state.sharingSubtitle == "共享中")
        #expect(state.statusItemToolTip == "Sillicon · 共享中")
        #expect(state.formattedPairingCode == "482 913")
        #expect(state.clipboardPairingCode == "482913")
        #expect(state.clientStatus == .waiting(availableWindowCount: 0))
        #expect(state.clientStatusTitle == "等待连接")
        #expect(state.clientStatusDetail == nil)

        // Updating available window count keeps waiting status with count detail
        state.updateAvailableWindowCount(4)
        #expect(state.clientStatus == .waiting(availableWindowCount: 4))
        #expect(state.clientStatusTitle == "等待连接")
        #expect(state.clientStatusDetail == "4 个窗口")

        // Connecting a remote client surfaces client name and shared window count
        state.updateConnectedClient(name: "ThinkPad X1 Carbon", windowCount: 3)
        #expect(state.clientStatus == .connected(clientName: "ThinkPad X1 Carbon", sharedWindowCount: 3))
        #expect(state.clientStatusTitle == "ThinkPad X1 Carbon")
        #expect(state.clientStatusDetail == "3 个窗口")

        // Toggling sharing off clears active client and updates copy/tooltip cleanly
        state.setSharingEnabled(false)
        #expect(state.isSharingEnabled == false)
        #expect(state.sharingSubtitle == "已关闭")
        #expect(state.statusItemToolTip == "Sillicon · 已关闭")
        #expect(state.connectedClientName == nil)
        #expect(state.connectedWindowCount == 0)
        #expect(state.clientStatus == .stopped)
        #expect(state.clientStatusTitle == "已关闭")
        #expect(state.clientStatusDetail == nil)

        // Re-enabling sharing returns to waiting state cleanly
        state.setSharingEnabled(true)
        #expect(state.isSharingEnabled == true)
        #expect(state.sharingSubtitle == "共享中")
        #expect(state.clientStatus == .waiting(availableWindowCount: 4))
        #expect(state.clientStatusTitle == "等待连接")
        #expect(state.clientStatusDetail == "4 个窗口")
    }
}
