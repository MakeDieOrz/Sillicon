// SPDX-License-Identifier: Apache-2.0 OR LicenseRef-Sillicon-Commercial
import AppKit
import ApplicationServices
import CoreGraphics
import Foundation

public enum TouchSynthesisPhase: String, Codable, Sendable {
    case tap
    case scrollPixelDelta
    case holdDrag150ms
    case longPressRightClick400ms
}

private struct CachedWindowInfo {
    var bounds: CGRect
    var pid: pid_t
    var fetchedAtNs: UInt64
}

private final class InputInjectionRuntimeState: @unchecked Sendable {
    static let shared = InputInjectionRuntimeState()

    let lock = NSLock()
    var windowCache: [UInt32: CachedWindowInfo] = [:]
    var lastDownTimeNs: UInt64 = 0
    var lastDownPt: CGPoint = .zero
    var lastDownButton: UInt8 = 0
    var currentClickCount: Int64 = 1
    var lastRaisedWindowId: UInt32 = 0
    var lastRaisedTimeNs: UInt64 = 0
    var lastCursorPt: CGPoint?
    var heldLeftCtrl = false
    var heldRightCtrl = false
    var heldLeftShift = false
    var heldRightShift = false
    var heldLeftAlt = false
    var heldRightAlt = false
    var heldLeftMeta = false
    var heldRightMeta = false
    var cursorHashesCache: [UInt64: UInt8]?
    lazy var eventSource: CGEventSource? = CGEventSource(stateID: .hidSystemState)

    var anyCtrlHeld: Bool { heldLeftCtrl || heldRightCtrl }
    var anyShiftHeld: Bool { heldLeftShift || heldRightShift }
    var anyAltHeld: Bool { heldLeftAlt || heldRightAlt }
    var anyMetaHeld: Bool { heldLeftMeta || heldRightMeta }
}

/// Tier 2 driverless `CGEvent` input, remote mouse/keyboard/IME Unicode injection & clipboard sync.
public enum InputInjector {
    public static func remapCommandModifiers(
        targetBundleId: String,
        ctrlPressed: Bool,
        cmdPressed: Bool
    ) -> CGEventFlags {
        let terminalBundles: Set<String> = [
            "com.apple.Terminal",
            "com.googlecode.iterm2",
            "dev.warp.Warp-Stable",
            "net.kovidgoyal.kitty",
            "com.github.wez.wezterm",
        ]
        var flags: CGEventFlags = []
        if terminalBundles.contains(targetBundleId) {
            if ctrlPressed { flags.insert(.maskControl) }
            if cmdPressed { flags.insert(.maskCommand) }
        } else {
            // GUI apps: map Windows/Linux Ctrl shortcuts to macOS Cmd seamlessly
            if ctrlPressed || cmdPressed { flags.insert(.maskCommand) }
        }
        return flags
    }

    /// Composes complete `CGEventFlags` from held modifier states and per-app Ctrl↔Cmd policy.
    public static func composeModifierFlags(
        targetBundleId: String,
        ctrlPressed: Bool,
        shiftPressed: Bool,
        altPressed: Bool,
        metaPressed: Bool,
        remapCtrlToCmd: Bool
    ) -> CGEventFlags {
        var flags: CGEventFlags = []
        if remapCtrlToCmd {
            flags.formUnion(
                remapCommandModifiers(
                    targetBundleId: targetBundleId,
                    ctrlPressed: ctrlPressed,
                    cmdPressed: metaPressed
                )
            )
        } else {
            if ctrlPressed { flags.insert(.maskControl) }
            if metaPressed { flags.insert(.maskCommand) }
        }
        if shiftPressed { flags.insert(.maskShift) }
        if altPressed { flags.insert(.maskAlternate) }
        return flags
    }

    /// Clears all tracked modifier key states and releases any held modifier keys on macOS.
    public static func resetHeldModifiers() {
        let state = InputInjectionRuntimeState.shared
        state.lock.lock()
        let src = state.eventSource
        var toRelease: [CGKeyCode] = []
        if state.heldLeftCtrl { toRelease.append(0x3B); state.heldLeftCtrl = false }
        if state.heldRightCtrl { toRelease.append(0x3E); state.heldRightCtrl = false }
        if state.heldLeftShift { toRelease.append(0x38); state.heldLeftShift = false }
        if state.heldRightShift { toRelease.append(0x3C); state.heldRightShift = false }
        if state.heldLeftAlt { toRelease.append(0x3A); state.heldLeftAlt = false }
        if state.heldRightAlt { toRelease.append(0x3D); state.heldRightAlt = false }
        if state.heldLeftMeta { toRelease.append(0x37); state.heldLeftMeta = false }
        if state.heldRightMeta { toRelease.append(0x36); state.heldRightMeta = false }
        let hadCmd = toRelease.contains(0x3B) || toRelease.contains(0x3E) ||
                     toRelease.contains(0x37) || toRelease.contains(0x36)
        state.lock.unlock()

        if hadCmd {
            CGEvent(keyboardEventSource: src, virtualKey: 0x37, keyDown: false)?.post(tap: .cghidEventTap)
        }
        for vk in toRelease {
            if let ev = CGEvent(keyboardEventSource: src, virtualKey: vk, keyDown: false) {
                ev.flags = []
                ev.post(tap: .cghidEventTap)
            }
        }
    }

    /// Maps a USB HID keyboard usage ID (Usage Page 0x07) to macOS virtual `CGKeyCode`.
    public static func cgKeyCode(forHidUsage usage: UInt16) -> CGKeyCode? {
        switch usage {
        case 0x04: return 0x00 // A
        case 0x05: return 0x0B // B
        case 0x06: return 0x08 // C
        case 0x07: return 0x02 // D
        case 0x08: return 0x0E // E
        case 0x09: return 0x03 // F
        case 0x0A: return 0x05 // G
        case 0x0B: return 0x04 // H
        case 0x0C: return 0x22 // I
        case 0x0D: return 0x26 // J
        case 0x0E: return 0x28 // K
        case 0x0F: return 0x25 // L
        case 0x10: return 0x2E // M
        case 0x11: return 0x2D // N
        case 0x12: return 0x1F // O
        case 0x13: return 0x23 // P
        case 0x14: return 0x0C // Q
        case 0x15: return 0x0F // R
        case 0x16: return 0x01 // S
        case 0x17: return 0x11 // T
        case 0x18: return 0x20 // U
        case 0x19: return 0x09 // V
        case 0x1A: return 0x0D // W
        case 0x1B: return 0x07 // X
        case 0x1C: return 0x10 // Y
        case 0x1D: return 0x06 // Z
        case 0x1E: return 0x12 // 1
        case 0x1F: return 0x13 // 2
        case 0x20: return 0x14 // 3
        case 0x21: return 0x15 // 4
        case 0x22: return 0x17 // 5
        case 0x23: return 0x16 // 6
        case 0x24: return 0x1A // 7
        case 0x25: return 0x1C // 8
        case 0x26: return 0x19 // 9
        case 0x27: return 0x1D // 0
        case 0x28: return 0x24 // Return
        case 0x29: return 0x35 // Escape
        case 0x2A: return 0x33 // Backspace / Delete
        case 0x2B: return 0x30 // Tab
        case 0x2C: return 0x31 // Space
        case 0x2D: return 0x1B // -
        case 0x2E: return 0x18 // =
        case 0x2F: return 0x21 // [
        case 0x30: return 0x1E // ]
        case 0x31: return 0x2A // \
        case 0x33: return 0x29 // ;
        case 0x34: return 0x27 // '
        case 0x35: return 0x32 // `
        case 0x36: return 0x2B // ,
        case 0x37: return 0x2F // .
        case 0x38: return 0x2C // /
        case 0x39: return 0x39 // Caps Lock
        case 0x3A: return 0x7A // F1
        case 0x3B: return 0x78 // F2
        case 0x3C: return 0x63 // F3
        case 0x3D: return 0x76 // F4
        case 0x3E: return 0x60 // F5
        case 0x3F: return 0x61 // F6
        case 0x40: return 0x62 // F7
        case 0x41: return 0x64 // F8
        case 0x42: return 0x65 // F9
        case 0x43: return 0x6D // F10
        case 0x44: return 0x67 // F11
        case 0x45: return 0x6F // F12
        case 0x4A: return 0x73 // Home
        case 0x4B: return 0x74 // Page Up
        case 0x4C: return 0x75 // Forward Delete
        case 0x4D: return 0x77 // End
        case 0x4E: return 0x79 // Page Down
        case 0x4F: return 0x7C // Right Arrow
        case 0x50: return 0x7B // Left Arrow
        case 0x51: return 0x7D // Down Arrow
        case 0x52: return 0x7E // Up Arrow
        case 0xE0: return 0x3B // Left Ctrl
        case 0xE1: return 0x38 // Left Shift
        case 0xE2: return 0x3A // Left Option / Alt
        case 0xE3: return 0x37 // Left Command / Meta
        case 0xE4: return 0x3E // Right Ctrl
        case 0xE5: return 0x3C // Right Shift
        case 0xE6: return 0x3D // Right Option / Alt
        case 0xE7: return 0x36 // Right Command / Meta
        default: return nil
        }
    }

    /// Computes macOS `mouseEventClickState` (`1 -> 2 -> 3`) for rapid sequential clicks.
    public static func nextClickCount(
        prevCount: Int64,
        prevTimeNs: UInt64,
        prevPoint: CGPoint,
        prevButton: UInt8,
        nowNs: UInt64,
        point: CGPoint,
        button: UInt8,
        intervalSec: Double = 0.50
    ) -> Int64 {
        guard prevTimeNs > 0, button == prevButton, nowNs >= prevTimeNs else {
            return 1
        }
        let elapsedSec = Double(nowNs - prevTimeNs) / 1_000_000_000.0
        let maxInterval = max(0.35, min(0.65, intervalSec))
        let dist = hypot(point.x - prevPoint.x, point.y - prevPoint.y)
        if elapsedSec <= maxInterval && dist <= 8.0 {
            return min(prevCount + 1, 3)
        }
        return 1
    }

    public static func postPointerMove(xPt: Double, yPt: Double) {
        let pt = CGPoint(x: xPt, y: yPt)
        let state = InputInjectionRuntimeState.shared
        state.lock.lock()
        let src = state.eventSource
        state.lastCursorPt = pt
        state.lock.unlock()
        if let ev = CGEvent(
            mouseEventSource: src,
            mouseType: .mouseMoved,
            mouseCursorPosition: pt,
            mouseButton: .left
        ) {
            ev.post(tap: .cghidEventTap)
        }
    }

    public static func resolveWindowBoundsAndPid(windowId: UInt32, maxAgeNs: UInt64) -> (
        bounds: CGRect, pid: pid_t
    )? {
        let nowNs = DispatchTime.now().uptimeNanoseconds
        let state = InputInjectionRuntimeState.shared
        state.lock.lock()
        if let cached = state.windowCache[windowId],
            nowNs >= cached.fetchedAtNs,
            (nowNs - cached.fetchedAtNs) <= maxAgeNs
        {
            state.lock.unlock()
            return (cached.bounds, cached.pid)
        }
        state.lock.unlock()

        guard
            let infoList = CGWindowListCopyWindowInfo([.optionIncludingWindow], windowId)
                as? [[String: Any]],
            let winInfo = infoList.first,
            let boundsDict = winInfo[kCGWindowBounds as String] as? NSDictionary,
            let bounds = CGRect(dictionaryRepresentation: boundsDict),
            let pid = winInfo[kCGWindowOwnerPID as String] as? pid_t
        else { return nil }

        state.lock.lock()
        state.windowCache[windowId] = CachedWindowInfo(bounds: bounds, pid: pid, fetchedAtNs: nowNs)
        state.lock.unlock()
        return (bounds, pid)
    }

    private static func extractAXPoint(_ ref: CFTypeRef?) -> CGPoint? {
        guard let ref, CFGetTypeID(ref) == AXValueGetTypeID() else { return nil }
        let axVal = ref as! AXValue
        guard AXValueGetType(axVal) == .cgPoint else { return nil }
        var pt = CGPoint.zero
        return AXValueGetValue(axVal, .cgPoint, &pt) ? pt : nil
    }

    private static func extractAXSize(_ ref: CFTypeRef?) -> CGSize? {
        guard let ref, CFGetTypeID(ref) == AXValueGetTypeID() else { return nil }
        let axVal = ref as! AXValue
        guard AXValueGetType(axVal) == .cgSize else { return nil }
        var sz = CGSize.zero
        return AXValueGetValue(axVal, .cgSize, &sz) ? sz : nil
    }

    /// Raises the specific target window (including multi-window Finder) using AXUIElement + app activation.
    private static func raiseTargetWindowIfNeeded(
        windowId: UInt32, pid: pid_t, bounds: CGRect
    ) {
        let nowNs = DispatchTime.now().uptimeNanoseconds
        let app = NSRunningApplication(processIdentifier: pid)
        let alreadyActive = app?.isActive ?? false

        let state = InputInjectionRuntimeState.shared
        state.lock.lock()
        let recentlyRaisedSameWindow =
            state.lastRaisedWindowId == windowId
            && alreadyActive
            && nowNs >= state.lastRaisedTimeNs
            && (nowNs - state.lastRaisedTimeNs) <= 400_000_000
        if recentlyRaisedSameWindow {
            state.lock.unlock()
            return
        }
        state.lastRaisedWindowId = windowId
        state.lastRaisedTimeNs = nowNs
        state.lock.unlock()

        app?.activate()

        if AXIsProcessTrusted() {
            let appElem = AXUIElementCreateApplication(pid)
            AXUIElementSetAttributeValue(appElem, kAXFrontmostAttribute as CFString, kCFBooleanTrue)

            var windowsRef: CFTypeRef?
            if AXUIElementCopyAttributeValue(appElem, kAXWindowsAttribute as CFString, &windowsRef)
                == .success,
                let axWindows = windowsRef as? [AXUIElement]
            {
                var bestWin: AXUIElement?
                var bestScore = Double.greatestFiniteMagnitude
                for win in axWindows {
                    var posRef: CFTypeRef?
                    var sizeRef: CFTypeRef?
                    AXUIElementCopyAttributeValue(win, kAXPositionAttribute as CFString, &posRef)
                    AXUIElementCopyAttributeValue(win, kAXSizeAttribute as CFString, &sizeRef)
                    guard let pt = extractAXPoint(posRef), let sz = extractAXSize(sizeRef) else {
                        continue
                    }
                    let score =
                        abs(pt.x - bounds.origin.x)
                        + abs(pt.y - bounds.origin.y)
                        + abs(sz.width - bounds.width)
                        + abs(sz.height - bounds.height)
                    if score < bestScore {
                        bestScore = score
                        bestWin = win
                    }
                }
                if let targetWin = bestWin, bestScore <= 48.0 {
                    AXUIElementSetAttributeValue(
                        targetWin, kAXMainAttribute as CFString, kCFBooleanTrue)
                    AXUIElementPerformAction(targetWin, kAXRaiseAction as CFString)
                }
            }
        }

        if !alreadyActive {
            // Brief settle once so WindowServer updates z-order before the click event hits.
            usleep(12_000)
        }
    }

    private static func findAXWindow(windowId: UInt32, pid: pid_t, expectedBounds: CGRect)
        -> AXUIElement?
    {
        guard AXIsProcessTrusted() else { return nil }
        let appElem = AXUIElementCreateApplication(pid)
        var windowsRef: CFTypeRef?
        guard AXUIElementCopyAttributeValue(appElem, kAXWindowsAttribute as CFString, &windowsRef)
            == .success,
            let axWindows = windowsRef as? [AXUIElement]
        else { return nil }

        var bestWin: AXUIElement?
        var bestScore = Double.greatestFiniteMagnitude
        for win in axWindows {
            var posRef: CFTypeRef?
            var sizeRef: CFTypeRef?
            AXUIElementCopyAttributeValue(win, kAXPositionAttribute as CFString, &posRef)
            AXUIElementCopyAttributeValue(win, kAXSizeAttribute as CFString, &sizeRef)
            guard let pt = extractAXPoint(posRef), let sz = extractAXSize(sizeRef) else {
                continue
            }
            let score =
                abs(pt.x - expectedBounds.origin.x)
                + abs(pt.y - expectedBounds.origin.y)
                + abs(sz.width - expectedBounds.width)
                + abs(sz.height - expectedBounds.height)
            if score < bestScore {
                bestScore = score
                bestWin = win
            }
        }
        if bestScore <= 64.0 {
            return bestWin
        }
        return axWindows.first
    }

    @discardableResult
    public static func resizeWindow(windowId: UInt32, widthPt: Double, heightPt: Double) -> Bool {
        guard AXIsProcessTrusted(),
            let target = resolveWindowBoundsAndPid(windowId: windowId, maxAgeNs: 200_000_000),
            let axWin = findAXWindow(
                windowId: windowId, pid: target.pid, expectedBounds: target.bounds)
        else { return false }

        var size = CGSize(
            width: max(240.0, min(3840.0, widthPt)),
            height: max(180.0, min(2160.0, heightPt))
        )
        guard let axVal = AXValueCreate(.cgSize, &size) else { return false }
        let err = AXUIElementSetAttributeValue(axWin, kAXSizeAttribute as CFString, axVal)
        let state = InputInjectionRuntimeState.shared
        state.lock.lock()
        state.windowCache.removeValue(forKey: windowId)
        state.lock.unlock()
        return err == .success
    }

    @discardableResult
    public static func setWindowFrame(windowId: UInt32, framePt: CGRect) -> Bool {
        guard AXIsProcessTrusted(),
            let target = resolveWindowBoundsAndPid(windowId: windowId, maxAgeNs: 500_000_000),
            let axWin = findAXWindow(
                windowId: windowId, pid: target.pid, expectedBounds: target.bounds)
        else { return false }

        var pt = framePt.origin
        var sz = CGSize(
            width: max(240.0, min(3840.0, framePt.width)),
            height: max(180.0, min(2160.0, framePt.height))
        )
        let okPos: Bool
        if let ptVal = AXValueCreate(.cgPoint, &pt) {
            okPos = AXUIElementSetAttributeValue(axWin, kAXPositionAttribute as CFString, ptVal) == .success
        } else {
            okPos = false
        }
        let okSz: Bool
        if let szVal = AXValueCreate(.cgSize, &sz) {
            okSz = AXUIElementSetAttributeValue(axWin, kAXSizeAttribute as CFString, szVal) == .success
        } else {
            okSz = false
        }
        let state = InputInjectionRuntimeState.shared
        state.lock.lock()
        state.windowCache.removeValue(forKey: windowId)
        state.lock.unlock()
        return okPos || okSz
    }

    @discardableResult
    public static func closeWindow(windowId: UInt32) -> Bool {
        guard AXIsProcessTrusted(),
            let target = resolveWindowBoundsAndPid(windowId: windowId, maxAgeNs: 500_000_000),
            let axWin = findAXWindow(
                windowId: windowId, pid: target.pid, expectedBounds: target.bounds)
        else { return false }

        var closeBtnRef: CFTypeRef?
        guard AXUIElementCopyAttributeValue(
            axWin, kAXCloseButtonAttribute as CFString, &closeBtnRef) == .success,
            let closeBtnRef
        else { return false }
        let closeBtn = closeBtnRef as! AXUIElement
        let err = AXUIElementPerformAction(closeBtn, kAXPressAction as CFString)
        let state = InputInjectionRuntimeState.shared
        state.lock.lock()
        state.windowCache.removeValue(forKey: windowId)
        state.lock.unlock()
        return err == .success
    }

    @discardableResult
    public static func launchApp(nameOrBundle: String) -> Bool {
        let query = nameOrBundle.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return false }

        var appUrl: URL?
        if query.contains(".") {
            appUrl = NSWorkspace.shared.urlForApplication(withBundleIdentifier: query)
        }
        if appUrl == nil {
            let candidates = [
                "/Applications/\(query).app",
                "/System/Applications/\(query).app",
                "/System/Applications/Utilities/\(query).app",
                "\(NSHomeDirectory())/Applications/\(query).app",
            ]
            for path in candidates where FileManager.default.fileExists(atPath: path) {
                appUrl = URL(fileURLWithPath: path)
                break
            }
        }
        if appUrl == nil {
            appUrl = NSWorkspace.shared.urlForApplication(withBundleIdentifier: query)
        }
        guard let url = appUrl else { return false }

        let cfg = NSWorkspace.OpenConfiguration()
        cfg.activates = true
        NSWorkspace.shared.openApplication(at: url, configuration: cfg) { _, _ in }
        return true
    }

    private static func hashCursor(_ cursor: NSCursor) -> UInt64? {
        guard let data = cursor.image.tiffRepresentation, !data.isEmpty else { return nil }
        var hash: UInt64 = 14695981039346656037
        for byte in data {
            hash ^= UInt64(byte)
            hash &*= 1099511628211
        }
        return hash
    }

    public static func currentSystemCursorKind() -> UInt8 {
        let state = InputInjectionRuntimeState.shared
        state.lock.lock()
        if state.cursorHashesCache == nil {
            var map: [UInt64: UInt8] = [:]
            let pairs: [(NSCursor, UInt8)] = [
                (.arrow, 0),
                (.iBeam, 1),
                (.pointingHand, 2),
                (.crosshair, 3),
                (.resizeLeftRight, 4),
                (.resizeUpDown, 5),
                (.openHand, 6),
                (.closedHand, 7),
                (.operationNotAllowed, 8),
            ]
            for (c, kind) in pairs {
                if let h = hashCursor(c) {
                    map[h] = kind
                }
            }
            state.cursorHashesCache = map
        }
        let cache = state.cursorHashesCache ?? [:]
        state.lock.unlock()

        guard let cur = NSCursor.currentSystem, let h = hashCursor(cur) else {
            return 0
        }
        return cache[h] ?? 0
    }

    /// Maps normalized `[0, 1]` coordinates inside `windowId` to global screen coordinates and posts a mouse/scroll CGEvent.
    public static func postWindowMouseAction(
        windowId: UInt32,
        kind: String,
        xNorm: Double,
        yNorm: Double,
        button: UInt8,
        deltaX: Double,
        deltaY: Double
    ) {
        let maxAgeNs: UInt64 = (kind == "move") ? 250_000_000 : 80_000_000
        guard let target = resolveWindowBoundsAndPid(windowId: windowId, maxAgeNs: maxAgeNs) else {
            return
        }
        let bounds = target.bounds
        let pid = target.pid

        let nx = max(0.0, min(1.0, xNorm))
        let ny = max(0.0, min(1.0, yNorm))
        let globalPt = CGPoint(
            x: bounds.origin.x + nx * bounds.width,
            y: bounds.origin.y + ny * bounds.height
        )

        if kind == "down" || kind == "scroll" {
            raiseTargetWindowIfNeeded(windowId: windowId, pid: pid, bounds: bounds)
        }

        let nowNs = DispatchTime.now().uptimeNanoseconds
        let state = InputInjectionRuntimeState.shared

        switch kind {
        case "move":
            state.lock.lock()
            let src = state.eventSource
            let prevPt = state.lastCursorPt
            let activeClickCount = state.currentClickCount
            let modFlags = composeModifierFlags(
                targetBundleId: "",
                ctrlPressed: state.anyCtrlHeld,
                shiftPressed: state.anyShiftHeld,
                altPressed: state.anyAltHeld,
                metaPressed: state.anyMetaHeld,
                remapCtrlToCmd: true
            )
            state.lastCursorPt = globalPt
            state.lock.unlock()

            let (evType, cgBtn): (CGEventType, CGMouseButton) =
                (button & 1) != 0
                ? (.leftMouseDragged, .left)
                : ((button & 2) != 0
                    ? (.rightMouseDragged, .right)
                    : ((button & 4) != 0 ? (.otherMouseDragged, .center) : (.mouseMoved, .left)))
            if let ev = CGEvent(
                mouseEventSource: src, mouseType: evType, mouseCursorPosition: globalPt,
                mouseButton: cgBtn)
            {
                if let prevPt {
                    ev.setIntegerValueField(
                        .mouseEventDeltaX, value: Int64((globalPt.x - prevPt.x).rounded()))
                    ev.setIntegerValueField(
                        .mouseEventDeltaY, value: Int64((globalPt.y - prevPt.y).rounded()))
                }
                if button != 0 {
                    ev.setIntegerValueField(.mouseEventClickState, value: activeClickCount)
                }
                ev.flags = modFlags
                ev.post(tap: .cghidEventTap)
            }
        case "down":
            let threshold = UserDefaults.standard.double(forKey: "com.apple.mouse.doubleClickThreshold")
            let dblInterval = threshold > 0.05 ? threshold : 0.50

            state.lock.lock()
            let src = state.eventSource
            let prevPt = state.lastCursorPt
            let modFlags = composeModifierFlags(
                targetBundleId: "",
                ctrlPressed: state.anyCtrlHeld,
                shiftPressed: state.anyShiftHeld,
                altPressed: state.anyAltHeld,
                metaPressed: state.anyMetaHeld,
                remapCtrlToCmd: true
            )
            let clickCount = nextClickCount(
                prevCount: state.currentClickCount,
                prevTimeNs: state.lastDownTimeNs,
                prevPoint: state.lastDownPt,
                prevButton: state.lastDownButton,
                nowNs: nowNs,
                point: globalPt,
                button: button,
                intervalSec: dblInterval
            )
            state.lastDownTimeNs = nowNs
            state.lastDownPt = globalPt
            state.lastDownButton = button
            state.currentClickCount = clickCount
            state.lastCursorPt = globalPt
            state.lock.unlock()

            if prevPt == nil || hypot(globalPt.x - prevPt!.x, globalPt.y - prevPt!.y) > 1.0 {
                if let moveEv = CGEvent(
                    mouseEventSource: src, mouseType: .mouseMoved, mouseCursorPosition: globalPt,
                    mouseButton: .left)
                {
                    moveEv.flags = modFlags
                    moveEv.post(tap: .cghidEventTap)
                }
            }

            let (evType, cgBtn): (CGEventType, CGMouseButton) =
                button == 2
                ? (.rightMouseDown, .right)
                : (button == 3 ? (.otherMouseDown, .center) : (.leftMouseDown, .left))
            if let ev = CGEvent(
                mouseEventSource: src, mouseType: evType, mouseCursorPosition: globalPt,
                mouseButton: cgBtn)
            {
                ev.setIntegerValueField(.mouseEventClickState, value: clickCount)
                ev.flags = modFlags
                ev.post(tap: .cghidEventTap)
            }
        case "up":
            state.lock.lock()
            let src = state.eventSource
            let clickCount = (button == state.lastDownButton) ? state.currentClickCount : 1
            let modFlags = composeModifierFlags(
                targetBundleId: "",
                ctrlPressed: state.anyCtrlHeld,
                shiftPressed: state.anyShiftHeld,
                altPressed: state.anyAltHeld,
                metaPressed: state.anyMetaHeld,
                remapCtrlToCmd: true
            )
            state.lastCursorPt = globalPt
            state.lock.unlock()

            let (evType, cgBtn): (CGEventType, CGMouseButton) =
                button == 2
                ? (.rightMouseUp, .right)
                : (button == 3 ? (.otherMouseUp, .center) : (.leftMouseUp, .left))
            if let ev = CGEvent(
                mouseEventSource: src, mouseType: evType, mouseCursorPosition: globalPt,
                mouseButton: cgBtn)
            {
                ev.setIntegerValueField(.mouseEventClickState, value: clickCount)
                ev.flags = modFlags
                ev.post(tap: .cghidEventTap)
            }
        case "scroll":
            postPointerMove(xPt: globalPt.x, yPt: globalPt.y)
            state.lock.lock()
            let src = state.eventSource
            let modFlags = composeModifierFlags(
                targetBundleId: "",
                ctrlPressed: state.anyCtrlHeld,
                shiftPressed: state.anyShiftHeld,
                altPressed: state.anyAltHeld,
                metaPressed: state.anyMetaHeld,
                remapCtrlToCmd: true
            )
            state.lock.unlock()
            if let scroll = CGEvent(
                scrollWheelEvent2Source: src,
                units: .pixel,
                wheelCount: 2,
                wheel1: Int32(deltaY.rounded()),
                wheel2: Int32(deltaX.rounded()),
                wheel3: 0
            ) {
                scroll.flags = modFlags
                scroll.post(tap: .cghidEventTap)
            }
        default:
            break
        }
    }

    public static func postKeyEvent(
        windowId: UInt32,
        targetBundleId: String,
        hidUsageCode: UInt16,
        pressed: Bool,
        remapCtrlToCmd: Bool
    ) {
        if hidUsageCode == 0xFFFF {
            resetHeldModifiers()
            return
        }
        if pressed, let target = resolveWindowBoundsAndPid(windowId: windowId, maxAgeNs: 200_000_000) {
            raiseTargetWindowIfNeeded(windowId: windowId, pid: target.pid, bounds: target.bounds)
        }

        let state = InputInjectionRuntimeState.shared
        state.lock.lock()
        let src = state.eventSource
        switch hidUsageCode {
        case 0xE0: state.heldLeftCtrl = pressed
        case 0xE4: state.heldRightCtrl = pressed
        case 0xE1: state.heldLeftShift = pressed
        case 0xE5: state.heldRightShift = pressed
        case 0xE2: state.heldLeftAlt = pressed
        case 0xE6: state.heldRightAlt = pressed
        case 0xE3: state.heldLeftMeta = pressed
        case 0xE7: state.heldRightMeta = pressed
        default: break
        }
        let flags = composeModifierFlags(
            targetBundleId: targetBundleId,
            ctrlPressed: state.anyCtrlHeld,
            shiftPressed: state.anyShiftHeld,
            altPressed: state.anyAltHeld,
            metaPressed: state.anyMetaHeld,
            remapCtrlToCmd: remapCtrlToCmd
        )
        state.lock.unlock()

        guard var vk = cgKeyCode(forHidUsage: hidUsageCode) else { return }
        if remapCtrlToCmd && (hidUsageCode == 0xE0 || hidUsageCode == 0xE4) && flags.contains(.maskCommand) {
            vk = 0x37 // Left Command key
        }
        if let ev = CGEvent(keyboardEventSource: src, virtualKey: vk, keyDown: pressed) {
            ev.flags = flags
            ev.post(tap: .cghidEventTap)
        }
    }

    /// Injects committed IME / CJK / Unicode text directly into the active Mac window without keycode mangling.
    public static func postUnicodeText(windowId: UInt32, text: String) {
        guard !text.isEmpty else { return }
        if let target = resolveWindowBoundsAndPid(windowId: windowId, maxAgeNs: 200_000_000) {
            raiseTargetWindowIfNeeded(windowId: windowId, pid: target.pid, bounds: target.bounds)
        }

        let state = InputInjectionRuntimeState.shared
        state.lock.lock()
        let src = state.eventSource
        state.lock.unlock()

        let utf16All = Array(text.utf16)
        var offset = 0
        while offset < utf16All.count {
            let chunkLen = min(16, utf16All.count - offset)
            let chunk = Array(utf16All[offset..<(offset + chunkLen)])
            if let down = CGEvent(keyboardEventSource: src, virtualKey: 0, keyDown: true),
                let up = CGEvent(keyboardEventSource: src, virtualKey: 0, keyDown: false)
            {
                down.flags = []
                up.flags = []
                chunk.withUnsafeBufferPointer { buf in
                    if let base = buf.baseAddress {
                        down.keyboardSetUnicodeString(stringLength: buf.count, unicodeString: base)
                        up.keyboardSetUnicodeString(stringLength: buf.count, unicodeString: base)
                    }
                }
                down.post(tap: .cghidEventTap)
                up.post(tap: .cghidEventTap)
            }
            offset += chunkLen
        }
    }

    public struct ClipboardSnapshot: Sendable {
        public let changeCount: Int
        public let text: String?
        public let pngData: Data?
    }

    public static func readClipboardText() -> String? {
        NSPasteboard.general.string(forType: .string)
    }

    public static func readClipboardSnapshot() -> ClipboardSnapshot {
        let pb = NSPasteboard.general
        let seq = pb.changeCount
        let text = pb.string(forType: .string)
        var png = pb.data(forType: .png)
        if (png == nil || png?.isEmpty == true),
            let tiff = pb.data(forType: .tiff),
            let rep = NSBitmapImageRep(data: tiff)
        {
            png = rep.representation(using: .png, properties: [:])
        }
        if let p = png, p.count > 16 * 1024 * 1024 {
            png = nil
        }
        return ClipboardSnapshot(changeCount: seq, text: text, pngData: png)
    }

    public static func writeClipboardText(_ text: String) {
        _ = writeClipboardTextReturningSeq(text)
    }

    @discardableResult
    public static func writeClipboardTextReturningSeq(_ text: String) -> Int {
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.setString(text, forType: .string)
        return pb.changeCount
    }

    @discardableResult
    public static func writeClipboardImagePng(_ pngData: Data) -> Int {
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.setData(pngData, forType: .png)
        return pb.changeCount
    }

    public static func finalizeDroppedFile(path: String, windowId: UInt32) {
        let url = URL(fileURLWithPath: path)
        guard FileManager.default.fileExists(atPath: url.path) else { return }

        let pb = NSPasteboard.general
        pb.clearContents()
        pb.writeObjects([url as NSURL])

        if windowId != 0,
            let target = resolveWindowBoundsAndPid(windowId: windowId, maxAgeNs: 500_000_000),
            let app = NSRunningApplication(processIdentifier: target.pid),
            app.bundleIdentifier == "com.apple.finder"
        {
            NSWorkspace.shared.activateFileViewerSelecting([url])
        }
    }

    public static func postTouchGesture(
        phase: TouchSynthesisPhase,
        xPt: Double,
        yPt: Double,
        deltaY: Int32 = 0
    ) {
        let pt = CGPoint(x: xPt, y: yPt)
        switch phase {
        case .tap:
            CGEvent(
                mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: pt,
                mouseButton: .left)?.post(tap: .cghidEventTap)
            CGEvent(
                mouseEventSource: nil, mouseType: .leftMouseUp, mouseCursorPosition: pt,
                mouseButton: .left)?.post(tap: .cghidEventTap)
        case .scrollPixelDelta:
            if let scroll = CGEvent(
                scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: deltaY,
                wheel2: 0, wheel3: 0)
            {
                scroll.post(tap: .cghidEventTap)
            }
        case .holdDrag150ms:
            CGEvent(
                mouseEventSource: nil, mouseType: .leftMouseDragged, mouseCursorPosition: pt,
                mouseButton: .left)?.post(tap: .cghidEventTap)
        case .longPressRightClick400ms:
            CGEvent(
                mouseEventSource: nil, mouseType: .rightMouseDown, mouseCursorPosition: pt,
                mouseButton: .right)?.post(tap: .cghidEventTap)
            CGEvent(
                mouseEventSource: nil, mouseType: .rightMouseUp, mouseCursorPosition: pt,
                mouseButton: .right)?.post(tap: .cghidEventTap)
        }
    }
}
