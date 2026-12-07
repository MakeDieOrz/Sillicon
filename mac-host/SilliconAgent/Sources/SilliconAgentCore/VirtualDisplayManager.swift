// SPDX-License-Identifier: Apache-2.0 OR LicenseRef-Sillicon-Commercial
import AppKit
import ApplicationServices
import CoreGraphics
import Foundation
import ObjectiveC

public struct VirtualDisplayInfo: Codable, Sendable, Equatable {
    public let active: Bool
    public let displayId: UInt32
    public let widthPx: UInt32
    public let heightPx: UInt32
    public let hiDPI: Bool
    public let headlessDetected: Bool

    public init(
        active: Bool,
        displayId: UInt32,
        widthPx: UInt32,
        heightPx: UInt32,
        hiDPI: Bool,
        headlessDetected: Bool
    ) {
        self.active = active
        self.displayId = displayId
        self.widthPx = widthPx
        self.heightPx = heightPx
        self.hiDPI = hiDPI
        self.headlessDetected = headlessDetected
    }
}

/// Manages headless/clamshell macOS `CGVirtualDisplay` instances via Objective-C runtime
/// selectors without private Apple header dependencies.
public final class VirtualDisplayManager: @unchecked Sendable {
    public static let shared = VirtualDisplayManager()

    private let queue = DispatchQueue(label: "com.sillicon.virtual-display")
    private let lock = NSLock()
    private var displays: [Int: (obj: AnyObject, info: VirtualDisplayInfo)] = [:]

    private init() {}

    public static func isRuntimeSupported() -> Bool {
        NSClassFromString("CGVirtualDisplay") != nil
            && NSClassFromString("CGVirtualDisplayDescriptor") != nil
            && NSClassFromString("CGVirtualDisplaySettings") != nil
            && NSClassFromString("CGVirtualDisplayMode") != nil
    }

    /// Detects headless or clamshell states where no awake local display is active.
    public static func detectClamshellOrHeadless() -> Bool {
        var count: UInt32 = 0
        var activeIds = [CGDirectDisplayID](repeating: 0, count: 16)
        guard CGGetActiveDisplayList(16, &activeIds, &count) == .success else {
            return true
        }
        if count == 0 {
            return true
        }
        for i in 0..<Int(count) {
            let did = activeIds[i]
            if CGDisplayIsAsleep(did) == 0 {
                return false
            }
        }
        return true
    }

    /// Pure projection mapping normalized UV slot boxes (`[0.0, 1.0]`) onto display bounds (points).
    public static func projectSlotRect(
        displayBounds: CGRect,
        uMin: Double,
        vMin: Double,
        uMax: Double,
        vMax: Double
    ) -> CGRect {
        let u0 = max(0.0, min(1.0, uMin))
        let v0 = max(0.0, min(1.0, vMin))
        let u1 = max(u0 + 0.05, min(1.0, uMax))
        let v1 = max(v0 + 0.05, min(1.0, vMax))
        return CGRect(
            x: displayBounds.origin.x + u0 * displayBounds.width,
            y: displayBounds.origin.y + v0 * displayBounds.height,
            width: max(240.0, (u1 - u0) * displayBounds.width),
            height: max(180.0, (v1 - v0) * displayBounds.height)
        )
    }

    public func currentInfo(index: Int = 0) -> VirtualDisplayInfo {
        let headless = Self.detectClamshellOrHeadless()
        lock.lock()
        let entry = displays[index]?.info
        lock.unlock()
        if let entry {
            return VirtualDisplayInfo(
                active: entry.active,
                displayId: entry.displayId,
                widthPx: entry.widthPx,
                heightPx: entry.heightPx,
                hiDPI: entry.hiDPI,
                headlessDetected: headless
            )
        }
        return VirtualDisplayInfo(
            active: false,
            displayId: 0,
            widthPx: 0,
            heightPx: 0,
            hiDPI: false,
            headlessDetected: headless
        )
    }

    public func enableDisplay(
        index: Int = 0,
        widthPx: UInt32 = 3840,
        heightPx: UInt32 = 2160,
        hiDPI: Bool = true
    ) -> VirtualDisplayInfo? {
        let report = HostEnvironmentProbe.probeCurrentHost()
        let maxDisplays = report.canvasPolicy.maxVirtualDisplays
        guard index >= 0 && index < maxDisplays else { return nil }

        let clampedW = min(widthPx, UInt32(report.canvasPolicy.maxCanvasWidthPx))
        let clampedH = min(heightPx, UInt32(report.canvasPolicy.maxCanvasHeightPx))
        let headless = Self.detectClamshellOrHeadless()

        lock.lock()
        if let existing = displays[index],
            existing.info.widthPx == clampedW,
            existing.info.heightPx == clampedH,
            existing.info.hiDPI == hiDPI
        {
            let info = VirtualDisplayInfo(
                active: true,
                displayId: existing.info.displayId,
                widthPx: clampedW,
                heightPx: clampedH,
                hiDPI: hiDPI,
                headlessDetected: headless
            )
            displays[index] = (existing.obj, info)
            lock.unlock()
            return info
        }
        displays.removeValue(forKey: index)
        lock.unlock()

        guard let created = createDynamicVirtualDisplay(
            index: index, widthPx: clampedW, heightPx: clampedH, hiDPI: hiDPI
        ) else {
            return nil
        }

        let info = VirtualDisplayInfo(
            active: true,
            displayId: created.displayId,
            widthPx: clampedW,
            heightPx: clampedH,
            hiDPI: hiDPI,
            headlessDetected: headless
        )
        lock.lock()
        displays[index] = (created.obj, info)
        lock.unlock()
        return info
    }

    public func disableAll() {
        lock.lock()
        displays.removeAll()
        lock.unlock()
    }

    @discardableResult
    public func tileWindowToSlot(
        windowId: UInt32,
        displayIndex: Int,
        uMin: Double,
        vMin: Double,
        uMax: Double,
        vMax: Double
    ) -> Bool {
        lock.lock()
        let vInfo = displays[displayIndex]?.info
        lock.unlock()
        guard let vInfo, vInfo.active, vInfo.displayId != 0 else {
            return false
        }
        let dBounds = CGDisplayBounds(vInfo.displayId)
        guard dBounds.width >= 240.0 && dBounds.height >= 180.0 else {
            return false
        }
        let targetRect = Self.projectSlotRect(
            displayBounds: dBounds, uMin: uMin, vMin: vMin, uMax: uMax, vMax: vMax)
        return InputInjector.setWindowFrame(windowId: windowId, framePt: targetRect)
    }

    private func createDynamicVirtualDisplay(
        index: Int,
        widthPx: UInt32,
        heightPx: UInt32,
        hiDPI: Bool
    ) -> (obj: AnyObject, displayId: UInt32)? {
        guard
            let descCls: AnyClass = NSClassFromString("CGVirtualDisplayDescriptor"),
            let modeCls: AnyClass = NSClassFromString("CGVirtualDisplayMode"),
            let settingsCls: AnyClass = NSClassFromString("CGVirtualDisplaySettings"),
            let dispCls: AnyClass = NSClassFromString("CGVirtualDisplay")
        else { return nil }

        guard let descObj = objcAllocInit(descCls) else { return nil }
        objcSetString(descObj, "setName:", "Sillicon Virtual Canvas \(index + 1)")
        objcSetUInt32(descObj, "setVendorID:", 0x5349)
        objcSetUInt32(descObj, "setProductID:", UInt32(0x1001 + index))
        objcSetUInt32(descObj, "setSerialNum:", UInt32(101 + index))
        objcSetUInt32(descObj, "setMaxPixelsWide:", widthPx)
        objcSetUInt32(descObj, "setMaxPixelsHigh:", heightPx)
        objcSetSize(descObj, "setSizeInMillimeters:", CGSize(width: 600.0, height: 340.0))
        objcSetPoint(descObj, "setRedPrimary:", CGPoint(x: 0.68, y: 0.32))
        objcSetPoint(descObj, "setGreenPrimary:", CGPoint(x: 0.265, y: 0.69))
        objcSetPoint(descObj, "setBluePrimary:", CGPoint(x: 0.15, y: 0.06))
        objcSetPoint(descObj, "setWhitePoint:", CGPoint(x: 0.3127, y: 0.329))
        objcSetObject(descObj, "setQueue:", queue)

        guard let dispObj = objcAllocInitWithObject(dispCls, "initWithDescriptor:", descObj) else {
            return nil
        }

        let logicalW = hiDPI ? max(1280, widthPx / 2) : widthPx
        let logicalH = hiDPI ? max(720, heightPx / 2) : heightPx
        guard
            let modeObj = objcAllocInitMode(
                modeCls, width: logicalW, height: logicalH, refreshRate: 60.0),
            let settingsObj = objcAllocInit(settingsCls)
        else { return nil }

        objcSetUInt32(settingsObj, "setHiDPI:", hiDPI ? 1 : 0)
        objcSetObject(settingsObj, "setModes:", [modeObj] as NSArray)

        let applied = objcCallBoolWithObject(dispObj, "applySettings:", settingsObj)
        let did = objcGetUInt32(dispObj, "displayID")
        guard applied && did != 0 else { return nil }
        return (dispObj, did)
    }

    // MARK: - Objective-C Runtime Invocations (No Private Headers Required)

    private func objcAllocInit(_ cls: AnyClass) -> AnyObject? {
        typealias AllocFn = @convention(c) (AnyClass, Selector) -> UnsafeMutableRawPointer?
        typealias InitFn = @convention(c) (UnsafeMutableRawPointer, Selector) -> UnsafeMutableRawPointer?
        let allocSel = sel_registerName("alloc")
        let initSel = sel_registerName("init")
        guard let allocImp = class_getMethodImplementation(object_getClass(cls), allocSel),
            let initImp = class_getMethodImplementation(cls, initSel)
        else { return nil }
        let allocFn = unsafeBitCast(allocImp, to: AllocFn.self)
        let initFn = unsafeBitCast(initImp, to: InitFn.self)
        guard let raw = allocFn(cls, allocSel),
            let inited = initFn(raw, initSel)
        else { return nil }
        return Unmanaged<AnyObject>.fromOpaque(inited).takeRetainedValue()
    }

    private func objcAllocInitWithObject(_ cls: AnyClass, _ selName: String, _ arg: AnyObject)
        -> AnyObject?
    {
        typealias AllocFn = @convention(c) (AnyClass, Selector) -> UnsafeMutableRawPointer?
        typealias InitObjFn = @convention(c) (
            UnsafeMutableRawPointer, Selector, AnyObject
        ) -> UnsafeMutableRawPointer?
        let allocSel = sel_registerName("alloc")
        let initSel = sel_registerName(selName)
        guard let allocImp = class_getMethodImplementation(object_getClass(cls), allocSel),
            let initImp = class_getMethodImplementation(cls, initSel)
        else { return nil }
        let allocFn = unsafeBitCast(allocImp, to: AllocFn.self)
        let initFn = unsafeBitCast(initImp, to: InitObjFn.self)
        guard let raw = allocFn(cls, allocSel),
            let inited = initFn(raw, initSel, arg)
        else { return nil }
        return Unmanaged<AnyObject>.fromOpaque(inited).takeRetainedValue()
    }

    private func objcAllocInitMode(
        _ cls: AnyClass, width: UInt32, height: UInt32, refreshRate: Double
    ) -> AnyObject? {
        typealias AllocFn = @convention(c) (AnyClass, Selector) -> UnsafeMutableRawPointer?
        typealias InitModeFn = @convention(c) (
            UnsafeMutableRawPointer, Selector, UInt32, UInt32, Double
        ) -> UnsafeMutableRawPointer?
        let allocSel = sel_registerName("alloc")
        let initSel = sel_registerName("initWithWidth:height:refreshRate:")
        guard let allocImp = class_getMethodImplementation(object_getClass(cls), allocSel),
            let initImp = class_getMethodImplementation(cls, initSel)
        else { return nil }
        let allocFn = unsafeBitCast(allocImp, to: AllocFn.self)
        let initFn = unsafeBitCast(initImp, to: InitModeFn.self)
        guard let raw = allocFn(cls, allocSel),
            let inited = initFn(raw, initSel, width, height, refreshRate)
        else { return nil }
        return Unmanaged<AnyObject>.fromOpaque(inited).takeRetainedValue()
    }

    private func objcSetString(_ obj: AnyObject, _ selName: String, _ val: String) {
        objcSetObject(obj, selName, val as NSString)
    }

    private func objcSetObject(_ obj: AnyObject, _ selName: String, _ val: AnyObject) {
        typealias Fn = @convention(c) (AnyObject, Selector, AnyObject) -> Void
        let sel = sel_registerName(selName)
        guard let cls = object_getClass(obj), let imp = class_getMethodImplementation(cls, sel)
        else { return }
        unsafeBitCast(imp, to: Fn.self)(obj, sel, val)
    }

    private func objcSetUInt32(_ obj: AnyObject, _ selName: String, _ val: UInt32) {
        typealias Fn = @convention(c) (AnyObject, Selector, UInt32) -> Void
        let sel = sel_registerName(selName)
        guard let cls = object_getClass(obj), let imp = class_getMethodImplementation(cls, sel)
        else { return }
        unsafeBitCast(imp, to: Fn.self)(obj, sel, val)
    }

    private func objcSetSize(_ obj: AnyObject, _ selName: String, _ val: CGSize) {
        typealias Fn = @convention(c) (AnyObject, Selector, CGSize) -> Void
        let sel = sel_registerName(selName)
        guard let cls = object_getClass(obj), let imp = class_getMethodImplementation(cls, sel)
        else { return }
        unsafeBitCast(imp, to: Fn.self)(obj, sel, val)
    }

    private func objcSetPoint(_ obj: AnyObject, _ selName: String, _ val: CGPoint) {
        typealias Fn = @convention(c) (AnyObject, Selector, CGPoint) -> Void
        let sel = sel_registerName(selName)
        guard let cls = object_getClass(obj), let imp = class_getMethodImplementation(cls, sel)
        else { return }
        unsafeBitCast(imp, to: Fn.self)(obj, sel, val)
    }

    private func objcCallBoolWithObject(_ obj: AnyObject, _ selName: String, _ val: AnyObject) -> Bool {
        typealias Fn = @convention(c) (AnyObject, Selector, AnyObject) -> ObjCBool
        let sel = sel_registerName(selName)
        guard let cls = object_getClass(obj), let imp = class_getMethodImplementation(cls, sel)
        else { return false }
        return unsafeBitCast(imp, to: Fn.self)(obj, sel, val).boolValue
    }

    private func objcGetUInt32(_ obj: AnyObject, _ selName: String) -> UInt32 {
        typealias Fn = @convention(c) (AnyObject, Selector) -> UInt32
        let sel = sel_registerName(selName)
        guard let cls = object_getClass(obj), let imp = class_getMethodImplementation(cls, sel)
        else { return 0 }
        return unsafeBitCast(imp, to: Fn.self)(obj, sel)
    }
}
