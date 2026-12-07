import AppKit
import CoreGraphics
import Foundation

public struct WindowBoundsPt: Codable, Sendable, Equatable {
    public let x: Double
    public let y: Double
    public let width: Double
    public let height: Double
}

public struct DiscoveredStandardWindow: Codable, Sendable, Equatable {
    public let windowId: UInt32
    public let ownerPid: Int32
    public let ownerName: String
    public let bundleIdentifier: String?
    public let title: String?
    public let layer: Int
    public let alpha: Double
    public let boundsPt: WindowBoundsPt
}

public struct DiscoveredOverflowPopup: Codable, Sendable, Equatable {
    public let popupId: UInt32
    public let parentId: UInt32
    public let relX: Double
    public let relY: Double
    public let width: Double
    public let height: Double
}

/// Prototype window enumerator backed by `CGWindowListCopyWindowInfo` for M0 discovery.
/// M1/M2 augments this with `AXUIElement` `AXStandardWindow` subrole filtering and `52pt`
/// unified toolbar hit-rect extraction.
public enum StandardWindowEnumerator {
    private static let excludedSystemBundleIds: Set<String> = [
        "com.apple.dock",
        "com.apple.WindowManager",
        "com.apple.controlcenter",
        "com.apple.systemuiserver",
        "com.apple.notificationcenterui",
        "com.apple.Spotlight",
        "app.makedie.Sillicon",
        "io.github.makedieorz.sillicon",
    ]

    public static func enumerateOnScreenStandardWindows() -> [DiscoveredStandardWindow] {
        let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
        guard
            let rawList = CGWindowListCopyWindowInfo(options, kCGNullWindowID)
                as? [[String: Any]]
        else {
            return []
        }

        var results: [DiscoveredStandardWindow] = []
        results.reserveCapacity(rawList.count)

        for entry in rawList {
            guard
                let layer = entry[kCGWindowLayer as String] as? Int,
                layer == 0,
                let windowId = entry[kCGWindowNumber as String] as? UInt32,
                let ownerPid = entry[kCGWindowOwnerPID as String] as? Int32
            else {
                continue
            }

            let alpha = (entry[kCGWindowAlpha as String] as? Double) ?? 1.0
            if alpha <= 0.01 {
                continue
            }

            guard
                let boundsDict = entry[kCGWindowBounds as String] as? NSDictionary,
                let cgRect = CGRect(dictionaryRepresentation: boundsDict),
                cgRect.width >= 120.0 && cgRect.height >= 80.0
            else {
                continue
            }

            let runningApp = NSRunningApplication(processIdentifier: ownerPid)
            let bundleId = runningApp?.bundleIdentifier
            if let bundleId, excludedSystemBundleIds.contains(bundleId) {
                continue
            }

            let ownerName =
                (entry[kCGWindowOwnerName as String] as? String)
                ?? runningApp?.localizedName
                ?? "Unknown"
            let title = entry[kCGWindowName as String] as? String

            results.append(
                DiscoveredStandardWindow(
                    windowId: windowId,
                    ownerPid: ownerPid,
                    ownerName: ownerName,
                    bundleIdentifier: bundleId,
                    title: title,
                    layer: layer,
                    alpha: alpha,
                    boundsPt: WindowBoundsPt(
                        x: cgRect.origin.x,
                        y: cgRect.origin.y,
                        width: cgRect.size.width,
                        height: cgRect.size.height
                    )
                )
            )
        }

        return results
    }

    /// Discovers auxiliary context menus, popovers, or sheets owned by `parentWindowId`
    /// that live at floating/popup window levels or extend outside `parentWindowId`'s bounds.
    public static func enumerateOverflowPopups(parentWindowId: UInt32) -> [DiscoveredOverflowPopup] {
        guard
            let parentList = CGWindowListCopyWindowInfo([.optionIncludingWindow], parentWindowId)
                as? [[String: Any]],
            let parentInfo = parentList.first,
            let parentBoundsDict = parentInfo[kCGWindowBounds as String] as? NSDictionary,
            let parentBounds = CGRect(dictionaryRepresentation: parentBoundsDict),
            let parentPid = parentInfo[kCGWindowOwnerPID as String] as? Int32
        else {
            return []
        }

        let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
        guard
            let rawList = CGWindowListCopyWindowInfo(options, kCGNullWindowID)
                as? [[String: Any]]
        else {
            return []
        }

        var popups: [DiscoveredOverflowPopup] = []
        for entry in rawList {
            guard
                let windowId = entry[kCGWindowNumber as String] as? UInt32,
                windowId != parentWindowId,
                let ownerPid = entry[kCGWindowOwnerPID as String] as? Int32,
                ownerPid == parentPid,
                let layer = entry[kCGWindowLayer as String] as? Int,
                layer > 0
            else {
                continue
            }
            let alpha = (entry[kCGWindowAlpha as String] as? Double) ?? 1.0
            if alpha <= 0.05 { continue }

            guard
                let boundsDict = entry[kCGWindowBounds as String] as? NSDictionary,
                let rect = CGRect(dictionaryRepresentation: boundsDict),
                rect.width >= 32.0,
                rect.height >= 20.0,
                rect.width <= 1400.0,
                rect.height <= 1200.0
            else {
                continue
            }

            if layer >= 20 || !parentBounds.contains(rect) {
                popups.append(
                    DiscoveredOverflowPopup(
                        popupId: windowId,
                        parentId: parentWindowId,
                        relX: rect.origin.x - parentBounds.origin.x,
                        relY: rect.origin.y - parentBounds.origin.y,
                        width: rect.width,
                        height: rect.height
                    )
                )
                if popups.count >= 8 {
                    break
                }
            }
        }
        return popups
    }

    /// Renders an application's icon into a straight `RGBA8` (`sizePx x sizePx`) buffer.
    public static func extractAppIconRgba(
        bundleId: String,
        ownerPid: Int32 = 0,
        sizePx: Int = 48
    ) -> (width: Int, height: Int, rgba: Data)? {
        let targetSizePx = max(16, min(128, sizePx))
        var iconImg: NSImage?
        if ownerPid > 0 {
            iconImg = NSRunningApplication(processIdentifier: ownerPid)?.icon
        }
        if iconImg == nil && !bundleId.isEmpty {
            iconImg = NSRunningApplication.runningApplications(withBundleIdentifier: bundleId).first?.icon
        }
        if iconImg == nil && !bundleId.isEmpty {
            if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleId) {
                iconImg = NSWorkspace.shared.icon(forFile: url.path)
            }
        }
        guard let iconImg else { return nil }

        let byteCount = targetSizePx * targetSizePx * 4
        var rgba = Data(count: byteCount)
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let ok: Bool = rgba.withUnsafeMutableBytes { buf in
            guard let base = buf.baseAddress,
                let ctx = CGContext(
                    data: base,
                    width: targetSizePx,
                    height: targetSizePx,
                    bitsPerComponent: 8,
                    bytesPerRow: targetSizePx * 4,
                    space: colorSpace,
                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
                        | CGBitmapInfo.byteOrder32Big.rawValue
                )
            else { return false }

            NSGraphicsContext.saveGraphicsState()
            let ngc = NSGraphicsContext(cgContext: ctx, flipped: false)
            NSGraphicsContext.current = ngc
            iconImg.draw(
                in: NSRect(x: 0, y: 0, width: targetSizePx, height: targetSizePx),
                from: .zero,
                operation: .sourceOver,
                fraction: 1.0
            )
            NSGraphicsContext.restoreGraphicsState()
            return true
        }
        guard ok else { return nil }

        // Unpremultiply so Win32 BITMAPV5, AppKit NSImage, and egui render crisp edges.
        rgba.withUnsafeMutableBytes { buf in
            let bytes = buf.bindMemory(to: UInt8.self)
            var idx = 0
            while idx + 3 < byteCount {
                let alpha = bytes[idx + 3]
                if alpha > 0 && alpha < 255 {
                    let alphaFactor = Double(alpha) / 255.0
                    bytes[idx + 0] = UInt8(min(255.0, (Double(bytes[idx + 0]) / alphaFactor).rounded()))
                    bytes[idx + 1] = UInt8(min(255.0, (Double(bytes[idx + 1]) / alphaFactor).rounded()))
                    bytes[idx + 2] = UInt8(min(255.0, (Double(bytes[idx + 2]) / alphaFactor).rounded()))
                }
                idx += 4
            }
        }

        return (targetSizePx, targetSizePx, rgba)
    }
}
