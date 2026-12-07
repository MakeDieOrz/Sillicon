import AppKit
import ApplicationServices
import Foundation

public struct HitRectPt: Codable, Sendable, Equatable {
    public let x: Double
    public let y: Double
    public let width: Double
    public let height: Double
    public let roleTag: String
}

public struct WindowAccessibilitySnapshot: Codable, Sendable, Equatable {
    public let pid: Int32
    public let bundleId: String
    public let title: String?
    public let subrole: String?
    public let topBarHeightPt: Double
    public let minWidthPt: Double?
    public let minHeightPt: Double?
    public let interactiveHitRects: [HitRectPt]
}

public struct MenuItemNode: Codable, Sendable, Equatable {
    public let title: String
    public let enabled: Bool
    public let shortcut: String?
    public let children: [MenuItemNode]

    public init(
        title: String,
        enabled: Bool,
        shortcut: String? = nil,
        children: [MenuItemNode] = []
    ) {
        self.title = title
        self.enabled = enabled
        self.shortcut = shortcut
        self.children = children
    }
}

public enum AccessibilityInspector {
    public static func isAccessibilityTrusted() -> Bool {
        AXIsProcessTrusted()
    }

    /// Extracts interactive rects inside the top `52pt` unified macOS toolbar (`WM_NCHITTEST` table).
    public static func inspectFrontmostOrPid(pid: Int32, topBarHeightPt: Double = 52.0)
        -> WindowAccessibilitySnapshot?
    {
        let app = NSRunningApplication(processIdentifier: pid)
        let bundleId = app?.bundleIdentifier ?? "unknown.bundle"

        // Always provide deterministic fallback traffic-light cluster rect even before TCC approval
        var fallbackRects: [HitRectPt] = [
            HitRectPt(
                x: 14,
                y: 12,
                width: 62,
                height: 24,
                roleTag: "AXCloseZoomMinimizeCluster"
            )
        ]

        guard AXIsProcessTrusted() else {
            return WindowAccessibilitySnapshot(
                pid: pid,
                bundleId: bundleId,
                title: app?.localizedName,
                subrole: "AXStandardWindow",
                topBarHeightPt: topBarHeightPt,
                minWidthPt: 480,
                minHeightPt: 320,
                interactiveHitRects: fallbackRects
            )
        }

        let appElem = AXUIElementCreateApplication(pid)
        var focusedWinRef: CFTypeRef?
        let err = AXUIElementCopyAttributeValue(
            appElem, kAXFocusedWindowAttribute as CFString, &focusedWinRef)
        guard err == .success, let winElem = focusedWinRef else {
            return WindowAccessibilitySnapshot(
                pid: pid,
                bundleId: bundleId,
                title: app?.localizedName,
                subrole: "AXStandardWindow",
                topBarHeightPt: topBarHeightPt,
                minWidthPt: nil,
                minHeightPt: nil,
                interactiveHitRects: fallbackRects
            )
        }

        let axWin = winElem as! AXUIElement
        let winOrigin = copyCGPointAttribute(axWin, attribute: kAXPositionAttribute) ?? .zero
        let title = copyStringAttribute(axWin, attribute: kAXTitleAttribute)
        let subrole = copyStringAttribute(axWin, attribute: kAXSubroleAttribute)
        let minSize = copyCGSizeAttribute(axWin, attribute: "AXMinimumSize")

        var discovered: [HitRectPt] = []
        collectTopBarInteractiveRects(
            element: axWin,
            winOrigin: winOrigin,
            topBarHeightPt: topBarHeightPt,
            depth: 0,
            out: &discovered
        )
        if !discovered.isEmpty {
            fallbackRects = discovered
        }

        return WindowAccessibilitySnapshot(
            pid: pid,
            bundleId: bundleId,
            title: title,
            subrole: subrole,
            topBarHeightPt: topBarHeightPt,
            minWidthPt: minSize.map { Double($0.width) },
            minHeightPt: minSize.map { Double($0.height) },
            interactiveHitRects: fallbackRects
        )
    }

    public static func inspectWindowTopBar(windowId: UInt32, topBarHeightPt: Double = 52.0)
        -> WindowAccessibilitySnapshot?
    {
        guard let target = InputInjector.resolveWindowBoundsAndPid(windowId: windowId, maxAgeNs: 500_000_000) else {
            return nil
        }
        return inspectFrontmostOrPid(pid: target.pid, topBarHeightPt: topBarHeightPt)
    }

    public static func formatShortcut(cmdChar: String?, modifiers: Int?) -> String? {
        guard let rawChar = cmdChar?.trimmingCharacters(in: .whitespacesAndNewlines),
            !rawChar.isEmpty
        else {
            return nil
        }
        let mods = modifiers ?? 0
        var out = ""
        if (mods & 0x04) != 0 { out += "⌃" }
        if (mods & 0x02) != 0 { out += "⌥" }
        if (mods & 0x01) != 0 { out += "⇧" }
        if (mods & 0x08) == 0 { out += "⌘" }
        out += rawChar.uppercased()
        return out
    }

    public static func serializeLazyMenuBar(windowId: UInt32) -> (
        bundleId: String, items: [MenuItemNode]
    ) {
        let target = InputInjector.resolveWindowBoundsAndPid(windowId: windowId, maxAgeNs: 500_000_000)
        let pid = target?.pid ?? NSWorkspace.shared.frontmostApplication?.processIdentifier ?? getpid()
        let bundleId = NSRunningApplication(processIdentifier: pid)?.bundleIdentifier ?? "unknown.bundle"
        return (bundleId, serializeLazyMenuBar(pid: pid))
    }

    public static func invokeMenuPath(windowId: UInt32, path: [String]) -> Bool {
        guard AXIsProcessTrusted(), !path.isEmpty,
            let target = InputInjector.resolveWindowBoundsAndPid(windowId: windowId, maxAgeNs: 500_000_000)
        else {
            return false
        }
        let appElem = AXUIElementCreateApplication(target.pid)
        var mbRef: CFTypeRef?
        guard
            AXUIElementCopyAttributeValue(appElem, kAXMenuBarAttribute as CFString, &mbRef)
                == .success,
            let mbElem = mbRef
        else {
            return false
        }
        guard let item = findMenuElement(in: (mbElem as! AXUIElement), path: path, depth: 0) else {
            return false
        }
        return AXUIElementPerformAction(item, kAXPressAction as CFString) == .success
    }

    public static func focusedCaretRectNormalized(windowId: UInt32) -> HitRectPt? {
        guard AXIsProcessTrusted(),
            let target = InputInjector.resolveWindowBoundsAndPid(windowId: windowId, maxAgeNs: 200_000_000),
            target.bounds.width > 1, target.bounds.height > 1
        else {
            return nil
        }
        let appElem = AXUIElementCreateApplication(target.pid)
        var focusedRef: CFTypeRef?
        guard
            AXUIElementCopyAttributeValue(appElem, kAXFocusedUIElementAttribute as CFString, &focusedRef)
                == .success,
            let focusedVal = focusedRef
        else {
            return nil
        }
        let focusedElem = focusedVal as! AXUIElement
        var rangeRef: CFTypeRef?
        guard
            AXUIElementCopyAttributeValue(
                focusedElem, kAXSelectedTextRangeAttribute as CFString, &rangeRef) == .success,
            let rangeVal = rangeRef
        else {
            return nil
        }
        var boundsRef: CFTypeRef?
        guard
            AXUIElementCopyParameterizedAttributeValue(
                focusedElem,
                kAXBoundsForRangeParameterizedAttribute as CFString,
                rangeVal,
                &boundsRef
            ) == .success,
            let boundsVal = boundsRef,
            CFGetTypeID(boundsVal) == AXValueGetTypeID()
        else {
            return nil
        }
        var rect = CGRect.zero
        guard AXValueGetValue(boundsVal as! AXValue, .cgRect, &rect) else {
            return nil
        }
        if rect.height <= 0 || rect.width < 0 {
            return nil
        }
        let xNorm = max(0.0, min(1.0, Double((rect.origin.x - target.bounds.origin.x) / target.bounds.width)))
        let yNorm = max(0.0, min(1.0, Double((rect.origin.y - target.bounds.origin.y) / target.bounds.height)))
        let wNorm = max(0.002, min(1.0, Double(rect.size.width / target.bounds.width)))
        let hNorm = max(0.01, min(0.5, Double(rect.size.height / target.bounds.height)))
        return HitRectPt(
            x: xNorm,
            y: yNorm,
            width: wNorm,
            height: hNorm,
            roleTag: "AXCaret"
        )
    }

    public static func serializeLazyMenuBar(pid: Int32) -> [MenuItemNode] {
        guard AXIsProcessTrusted() else {
            return [
                MenuItemNode(
                    title: "File",
                    enabled: true,
                    children: [
                        MenuItemNode(title: "New Window", enabled: true, shortcut: "⌘N", children: []),
                        MenuItemNode(title: "Close", enabled: true, shortcut: "⌘W", children: []),
                    ]
                ),
                MenuItemNode(
                    title: "Edit",
                    enabled: true,
                    children: [
                        MenuItemNode(title: "Copy", enabled: true, shortcut: "⌘C", children: []),
                        MenuItemNode(title: "Paste", enabled: true, shortcut: "⌘V", children: []),
                    ]
                ),
            ]
        }

        let appElem = AXUIElementCreateApplication(pid)
        var mbRef: CFTypeRef?
        guard
            AXUIElementCopyAttributeValue(appElem, kAXMenuBarAttribute as CFString, &mbRef)
                == .success,
            let mbElem = mbRef
        else {
            return []
        }

        return extractMenuChildren(mbElem as! AXUIElement, depth: 0)
    }

    private static func findMenuElement(
        in container: AXUIElement,
        path: [String],
        depth: Int
    ) -> AXUIElement? {
        if depth >= path.count { return nil }
        var childrenRef: CFTypeRef?
        guard
            AXUIElementCopyAttributeValue(container, kAXChildrenAttribute as CFString, &childrenRef)
                == .success,
            let children = childrenRef as? [AXUIElement]
        else {
            return nil
        }
        let targetTitle = path[depth]
        for child in children {
            let role = copyStringAttribute(child, attribute: kAXRoleAttribute)
            if role == "AXMenu" {
                if let found = findMenuElement(in: child, path: path, depth: depth) {
                    return found
                }
                continue
            }
            if let title = copyStringAttribute(child, attribute: kAXTitleAttribute),
                title == targetTitle
            {
                if depth == path.count - 1 {
                    return child
                }
                if let found = findMenuElement(in: child, path: path, depth: depth + 1) {
                    return found
                }
            }
        }
        return nil
    }

    private static func extractMenuChildren(_ element: AXUIElement, depth: Int) -> [MenuItemNode] {
        if depth > 4 { return [] }
        var childrenRef: CFTypeRef?
        guard
            AXUIElementCopyAttributeValue(element, kAXChildrenAttribute as CFString, &childrenRef)
                == .success,
            let children = childrenRef as? [AXUIElement]
        else {
            return []
        }
        var out: [MenuItemNode] = []
        for child in children.prefix(32) {
            let role = copyStringAttribute(child, attribute: kAXRoleAttribute)
            if role == "AXMenu" {
                out.append(contentsOf: extractMenuChildren(child, depth: depth))
                continue
            }
            guard let title = copyStringAttribute(child, attribute: kAXTitleAttribute),
                !title.isEmpty
            else {
                continue
            }
            var enabledRef: CFTypeRef?
            let enabled: Bool
            if AXUIElementCopyAttributeValue(child, kAXEnabledAttribute as CFString, &enabledRef)
                == .success,
                let b = enabledRef as? Bool
            {
                enabled = b
            } else {
                enabled = true
            }
            let cmdChar = copyStringAttribute(child, attribute: "AXMenuItemCmdChar")
            var modRef: CFTypeRef?
            var modInt: Int?
            if AXUIElementCopyAttributeValue(
                child, "AXMenuItemCmdModifiers" as CFString, &modRef) == .success,
                let n = modRef as? NSNumber
            {
                modInt = n.intValue
            }
            let shortcut = formatShortcut(cmdChar: cmdChar, modifiers: modInt)
            out.append(
                MenuItemNode(
                    title: title,
                    enabled: enabled,
                    shortcut: shortcut,
                    children: extractMenuChildren(child, depth: depth + 1)
                )
            )
        }
        return out
    }

    private static func collectTopBarInteractiveRects(
        element: AXUIElement,
        winOrigin: CGPoint,
        topBarHeightPt: Double,
        depth: Int,
        out: inout [HitRectPt]
    ) {
        if depth > 4 || out.count >= 48 { return }
        if let role = copyStringAttribute(element, attribute: kAXRoleAttribute),
            ["AXButton", "AXTabGroup", "AXRadioButton", "AXTextField", "AXPopUpButton"].contains(
                role),
            let pos = copyCGPointAttribute(element, attribute: kAXPositionAttribute),
            let size = copyCGSizeAttribute(element, attribute: kAXSizeAttribute)
        {
            let relY = Double(pos.y - winOrigin.y)
            if relY >= 0 && relY <= topBarHeightPt && size.width > 2 && size.height > 2 {
                out.append(
                    HitRectPt(
                        x: Double(pos.x - winOrigin.x),
                        y: relY,
                        width: Double(size.width),
                        height: Double(size.height),
                        roleTag: role
                    )
                )
            }
        }

        var childrenRef: CFTypeRef?
        if AXUIElementCopyAttributeValue(element, kAXChildrenAttribute as CFString, &childrenRef)
            == .success,
            let children = childrenRef as? [AXUIElement]
        {
            for child in children.prefix(32) {
                collectTopBarInteractiveRects(
                    element: child,
                    winOrigin: winOrigin,
                    topBarHeightPt: topBarHeightPt,
                    depth: depth + 1,
                    out: &out
                )
            }
        }
    }

    private static func copyStringAttribute(_ elem: AXUIElement, attribute: String) -> String? {
        var ref: CFTypeRef?
        guard AXUIElementCopyAttributeValue(elem, attribute as CFString, &ref) == .success else {
            return nil
        }
        return ref as? String
    }

    private static func copyCGPointAttribute(_ elem: AXUIElement, attribute: String) -> CGPoint? {
        var ref: CFTypeRef?
        guard AXUIElementCopyAttributeValue(elem, attribute as CFString, &ref) == .success,
            let val = ref,
            CFGetTypeID(val) == AXValueGetTypeID()
        else {
            return nil
        }
        var pt = CGPoint.zero
        AXValueGetValue(val as! AXValue, .cgPoint, &pt)
        return pt
    }

    private static func copyCGSizeAttribute(_ elem: AXUIElement, attribute: String) -> CGSize? {
        var ref: CFTypeRef?
        guard AXUIElementCopyAttributeValue(elem, attribute as CFString, &ref) == .success,
            let val = ref,
            CFGetTypeID(val) == AXValueGetTypeID()
        else {
            return nil
        }
        var sz = CGSize.zero
        AXValueGetValue(val as! AXValue, .cgSize, &sz)
        return sz
    }
}
