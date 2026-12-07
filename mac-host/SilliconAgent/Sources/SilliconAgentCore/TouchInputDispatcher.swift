// SPDX-License-Identifier: Apache-2.0 OR LicenseRef-Sillicon-Commercial
import AppKit
import CoreGraphics
import Foundation
import IOKit

public struct SilliconTouchContactInput: Decodable, Sendable, Equatable {
    public let contactId: UInt32
    public let xNorm: Double
    public let yNorm: Double
    public let pressure: Double
    public let altitudeRad: Double?
    public let azimuthRad: Double?

    public init(
        contactId: UInt32,
        xNorm: Double,
        yNorm: Double,
        pressure: Double,
        altitudeRad: Double? = nil,
        azimuthRad: Double? = nil
    ) {
        self.contactId = contactId
        self.xNorm = xNorm
        self.yNorm = yNorm
        self.pressure = pressure
        self.altitudeRad = altitudeRad
        self.azimuthRad = azimuthRad
    }
}

public struct TouchDriverStatusSnapshot: Codable, Sendable, Equatable {
    public let driverkitConnected: Bool
    public let activeTier: String
}

public enum SynthesizedTouchAction: Equatable, Sendable {
    case mouseMove(xPt: Double, yPt: Double)
    case mouseDown(xPt: Double, yPt: Double, button: UInt8)
    case mouseDrag(xPt: Double, yPt: Double)
    case mouseUp(xPt: Double, yPt: Double, button: UInt8)
    case scrollPixel(xPt: Double, yPt: Double, deltaX: Double, deltaY: Double)
    case zoomStep(zoomIn: Bool)
}

public enum SilliconTouchWireEncoder {
    public static let wireMagic: UInt32 = 0x5349_5443
    public static let wireVersion: UInt16 = 1
    public static let maxContacts: Int = 10
    public static let frameWireByteSize: Int = 124
    public static let hidReportByteSize: Int = 82
    public static let selectorSubmitFrame: UInt32 = 0

    /// Packs `SilliconTouchFrameWire` identically to `SilliconTouchWire.h`.
    public static func encodeFrameWire(
        windowId: UInt64,
        timestampNs: UInt64,
        contacts: [SilliconTouchContactInput]
    ) -> Data {
        var out = Data(count: frameWireByteSize)
        let count = min(contacts.count, maxContacts)
        out.withUnsafeMutableBytes { raw in
            guard let ptr = raw.baseAddress else { return }
            ptr.storeBytes(of: wireMagic.littleEndian, toByteOffset: 0, as: UInt32.self)
            ptr.storeBytes(of: wireVersion.littleEndian, toByteOffset: 4, as: UInt16.self)
            ptr.storeBytes(of: UInt16(count).littleEndian, toByteOffset: 6, as: UInt16.self)
            ptr.storeBytes(of: windowId.littleEndian, toByteOffset: 8, as: UInt64.self)
            ptr.storeBytes(of: timestampNs.littleEndian, toByteOffset: 16, as: UInt64.self)

            for idx in 0..<count {
                let contact = contacts[idx]
                let baseOffset = 24 + idx * 10
                let clampedX = max(0.0, min(1.0, contact.xNorm))
                let clampedY = max(0.0, min(1.0, contact.yNorm))
                let logicalX = UInt16((clampedX * 32767.0).rounded())
                let logicalY = UInt16((clampedY * 32767.0).rounded())
                let logicalPressure = UInt16((max(0.0, min(1.0, contact.pressure)) * 1023.0).rounded())
                let tipFlags: UInt8 = contact.pressure > 0.01 ? 0x03 : 0x02

                let altitude = contact.altitudeRad ?? (.pi * 0.5)
                let azimuth = contact.azimuthRad ?? 0.0
                let tiltMagnitude = max(0.0, min(1.0, ((.pi * 0.5) - altitude) / (.pi * 0.5)))
                let xTiltDeg = Int8(max(-60.0, min(60.0, (cos(azimuth) * tiltMagnitude * 60.0).rounded())))
                let yTiltDeg = Int8(max(-60.0, min(60.0, (sin(azimuth) * tiltMagnitude * 60.0).rounded())))

                ptr.storeBytes(of: UInt8(truncatingIfNeeded: contact.contactId), toByteOffset: baseOffset + 0, as: UInt8.self)
                ptr.storeBytes(of: tipFlags, toByteOffset: baseOffset + 1, as: UInt8.self)
                ptr.storeBytes(of: logicalX.littleEndian, toByteOffset: baseOffset + 2, as: UInt16.self)
                ptr.storeBytes(of: logicalY.littleEndian, toByteOffset: baseOffset + 4, as: UInt16.self)
                ptr.storeBytes(of: logicalPressure.littleEndian, toByteOffset: baseOffset + 6, as: UInt16.self)
                ptr.storeBytes(of: xTiltDeg, toByteOffset: baseOffset + 8, as: Int8.self)
                ptr.storeBytes(of: yTiltDeg, toByteOffset: baseOffset + 9, as: Int8.self)
            }
        }
        return out
    }

    /// Packs the exact 82-byte USB HID Input Report (`Report ID 0x01`) verified by `SilliconTouchWire.h`.
    public static func encodeHidReport(contacts: [SilliconTouchContactInput]) -> Data {
        var out = Data(count: hidReportByteSize)
        let count = min(contacts.count, maxContacts)
        out[0] = 0x01
        out.withUnsafeMutableBytes { raw in
            guard let ptr = raw.baseAddress else { return }
            for idx in 0..<count {
                let contact = contacts[idx]
                let baseOffset = 1 + idx * 8
                let logicalX = UInt16((max(0.0, min(1.0, contact.xNorm)) * 32767.0).rounded())
                let logicalY = UInt16((max(0.0, min(1.0, contact.yNorm)) * 32767.0).rounded())
                let logicalPressure = UInt16((max(0.0, min(1.0, contact.pressure)) * 1023.0).rounded())
                let tipFlags: UInt8 = contact.pressure > 0.01 ? 0x03 : 0x02

                ptr.storeBytes(of: tipFlags, toByteOffset: baseOffset + 0, as: UInt8.self)
                ptr.storeBytes(of: UInt8(truncatingIfNeeded: contact.contactId), toByteOffset: baseOffset + 1, as: UInt8.self)
                ptr.storeBytes(of: logicalX.littleEndian, toByteOffset: baseOffset + 2, as: UInt16.self)
                ptr.storeBytes(of: logicalY.littleEndian, toByteOffset: baseOffset + 4, as: UInt16.self)
                ptr.storeBytes(of: logicalPressure.littleEndian, toByteOffset: baseOffset + 6, as: UInt16.self)
            }
        }
        out[81] = UInt8(count)
        return out
    }
}

private final class DriverKitTouchClient: @unchecked Sendable {
    private let lock = NSLock()
    private var connection: io_connect_t = 0
    private var lastProbeNs: UInt64 = 0

    func isAvailable() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return ensureConnectedLocked()
    }

    func submitFrame(_ wireData: Data) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        guard ensureConnectedLocked(), wireData.count == SilliconTouchWireEncoder.frameWireByteSize else {
            return false
        }
        let kernResult = wireData.withUnsafeBytes { raw in
            IOConnectCallStructMethod(
                connection,
                SilliconTouchWireEncoder.selectorSubmitFrame,
                raw.baseAddress,
                wireData.count,
                nil,
                nil
            )
        }
        if kernResult != KERN_SUCCESS {
            IOServiceClose(connection)
            connection = 0
            return false
        }
        return true
    }

    private func ensureConnectedLocked() -> Bool {
        if connection != 0 {
            return true
        }
        let nowNs = DispatchTime.now().uptimeNanoseconds
        if nowNs > lastProbeNs && (nowNs - lastProbeNs) < 2_000_000_000 {
            return false
        }
        lastProbeNs = nowNs

        guard let matching = IOServiceMatching("SilliconTouchDriver") else {
            return false
        }
        let service = IOServiceGetMatchingService(kIOMainPortDefault, matching)
        guard service != IO_OBJECT_NULL else {
            return false
        }
        defer { IOObjectRelease(service) }

        var conn: io_connect_t = 0
        let kr = IOServiceOpen(service, mach_task_self_, 0, &conn)
        guard kr == KERN_SUCCESS, conn != 0 else {
            return false
        }
        connection = conn
        return true
    }
}

/// Deterministic Tier 2 state machine converting multi-touch contacts into macOS `CGEvent` actions:
/// - `<400ms` single-finger tap -> left click
/// - `>=150ms` hold + move -> left drag
/// - `>=400ms` stationary hold -> right click
/// - two-finger pan -> `0ms` immediate pixel-delta scroll
/// - two-finger pinch -> `Cmd+` / `Cmd-` zoom steps
public final class TouchGestureSynthesizer: @unchecked Sendable {
    private let lock = NSLock()
    private var primaryContactId: UInt32?
    private var downMs: UInt64 = 0
    private var anchorPt: CGPoint = .zero
    private var lastPrimaryPt: CGPoint = .zero
    private var dragging: Bool = false
    private var longPressed: Bool = false

    private var prevTwoCentroid: CGPoint?
    private var prevTwoDist: Double?
    private var pinchAccumPt: Double = 0.0

    public init() {}

    public func processFrame(
        nowMs: UInt64,
        windowFrame: CGRect,
        contacts: [SilliconTouchContactInput]
    ) -> [SynthesizedTouchAction] {
        lock.lock()
        defer { lock.unlock() }

        let active = contacts.filter { $0.pressure > 0.01 }

        if active.count >= 2 {
            let firstPoint = pointInWindow(active[0], frame: windowFrame)
            let secondPoint = pointInWindow(active[1], frame: windowFrame)
            let centroidX = (firstPoint.x + secondPoint.x) * 0.5
            let centroidY = (firstPoint.y + secondPoint.y) * 0.5
            let contactDistance = hypot(secondPoint.x - firstPoint.x, secondPoint.y - firstPoint.y)

            var actions: [SynthesizedTouchAction] = []
            if dragging {
                dragging = false
                actions.append(.mouseUp(xPt: lastPrimaryPt.x, yPt: lastPrimaryPt.y, button: 1))
            }
            primaryContactId = nil
            longPressed = false

            if let previousCentroid = prevTwoCentroid {
                let deltaX = centroidX - previousCentroid.x
                let deltaY = centroidY - previousCentroid.y
                if abs(deltaX) >= 0.5 || abs(deltaY) >= 0.5 {
                    actions.append(.scrollPixel(xPt: centroidX, yPt: centroidY, deltaX: deltaX, deltaY: deltaY))
                }
            }
            if let previousDistance = prevTwoDist {
                pinchAccumPt += (contactDistance - previousDistance)
                if abs(pinchAccumPt) >= 18.0 {
                    actions.append(.zoomStep(zoomIn: pinchAccumPt > 0))
                    pinchAccumPt = 0.0
                }
            }
            prevTwoCentroid = CGPoint(x: centroidX, y: centroidY)
            prevTwoDist = contactDistance
            return actions
        }

        prevTwoCentroid = nil
        prevTwoDist = nil
        pinchAccumPt = 0.0

        if let first = active.first {
            let pt = pointInWindow(first, frame: windowFrame)
            if primaryContactId != first.contactId {
                var actions: [SynthesizedTouchAction] = []
                if dragging {
                    actions.append(.mouseUp(xPt: lastPrimaryPt.x, yPt: lastPrimaryPt.y, button: 1))
                }
                primaryContactId = first.contactId
                downMs = nowMs
                anchorPt = pt
                lastPrimaryPt = pt
                dragging = false
                longPressed = false
                actions.append(.mouseMove(xPt: pt.x, yPt: pt.y))
                return actions
            }

            let elapsed = nowMs >= downMs ? (nowMs - downMs) : 0
            let drift = hypot(pt.x - anchorPt.x, pt.y - anchorPt.y)
            lastPrimaryPt = pt

            if !dragging && !longPressed && elapsed >= 400 && drift < 12.0 {
                longPressed = true
                return [
                    .mouseDown(xPt: pt.x, yPt: pt.y, button: 2),
                    .mouseUp(xPt: pt.x, yPt: pt.y, button: 2),
                ]
            }

            if !dragging && !longPressed && ((elapsed >= 150 && drift >= 6.0) || drift >= 16.0) {
                dragging = true
                return [
                    .mouseDown(xPt: anchorPt.x, yPt: anchorPt.y, button: 1),
                    .mouseDrag(xPt: pt.x, yPt: pt.y),
                ]
            }

            if dragging {
                return [.mouseDrag(xPt: pt.x, yPt: pt.y)]
            }
            return [.mouseMove(xPt: pt.x, yPt: pt.y)]
        }

        // All contacts released
        if primaryContactId != nil {
            let pt = lastPrimaryPt
            let elapsed = nowMs >= downMs ? (nowMs - downMs) : 0
            let wasDragging = dragging
            let wasLongPressed = longPressed
            primaryContactId = nil
            dragging = false
            longPressed = false

            if wasDragging {
                return [.mouseUp(xPt: pt.x, yPt: pt.y, button: 1)]
            }
            if !wasLongPressed && elapsed < 400 {
                return [
                    .mouseDown(xPt: pt.x, yPt: pt.y, button: 1),
                    .mouseUp(xPt: pt.x, yPt: pt.y, button: 1),
                ]
            }
        }
        return []
    }

    private func pointInWindow(_ c: SilliconTouchContactInput, frame: CGRect) -> CGPoint {
        let nx = max(0.0, min(1.0, c.xNorm))
        let ny = max(0.0, min(1.0, c.yNorm))
        return CGPoint(
            x: frame.origin.x + nx * frame.width,
            y: frame.origin.y + ny * frame.height
        )
    }
}

public final class TouchInputDispatcher: @unchecked Sendable {
    public static let shared = TouchInputDispatcher()

    private let driverkit = DriverKitTouchClient()
    private let synthesizer = TouchGestureSynthesizer()
    private let eventSource = CGEventSource(stateID: .hidSystemState)

    private init() {}

    public func currentStatus(requestedTier: String? = nil) -> TouchDriverStatusSnapshot {
        let driverKitReady = driverkit.isAvailable()
        if driverKitReady && (requestedTier == nil || requestedTier == "Tier1HidDigitizer") {
            return TouchDriverStatusSnapshot(
                driverkitConnected: true,
                activeTier: "Tier1HidDigitizer"
            )
        }
        if requestedTier == "Tier3TrackpadHoverAndStylus" {
            return TouchDriverStatusSnapshot(
                driverkitConnected: driverKitReady,
                activeTier: "Tier3TrackpadHoverAndStylus"
            )
        }
        return TouchDriverStatusSnapshot(
            driverkitConnected: driverKitReady,
            activeTier: "Tier2CgEventGestureSynth"
        )
    }

    public func dispatch(
        windowId: UInt32,
        tier: String?,
        contacts: [SilliconTouchContactInput]
    ) {
        let target = InputInjector.resolveWindowBoundsAndPid(windowId: windowId, maxAgeNs: 200_000_000)
        let windowFrame = target?.bounds ?? CGRect(x: 0, y: 0, width: 1280, height: 800)

        // Tier 1: Direct HIDDriverKit 0x0D/0x04 digitizer injection when dext is connected.
        if tier != "Tier2CgEventGestureSynth" && tier != "Tier3TrackpadHoverAndStylus" {
            let nowNs = DispatchTime.now().uptimeNanoseconds
            let wire = SilliconTouchWireEncoder.encodeFrameWire(
                windowId: UInt64(windowId),
                timestampNs: nowNs,
                contacts: contacts
            )
            if driverkit.submitFrame(wire) {
                return
            }
        }

        let nowMs = DispatchTime.now().uptimeNanoseconds / 1_000_000
        let actions = synthesizer.processFrame(
            nowMs: nowMs,
            windowFrame: windowFrame,
            contacts: contacts
        )
        let primaryContact = contacts.first
        let hasStylus = tier == "Tier3TrackpadHoverAndStylus" ||
            (primaryContact?.altitudeRad != nil) ||
            (primaryContact?.azimuthRad != nil)

        for action in actions {
            execute(action: action, stylusContact: hasStylus ? primaryContact : nil)
        }
    }

    private func execute(action: SynthesizedTouchAction, stylusContact: SilliconTouchContactInput?) {
        switch action {
        case .mouseMove(let xPt, let yPt):
            if let ev = CGEvent(
                mouseEventSource: eventSource,
                mouseType: .mouseMoved,
                mouseCursorPosition: CGPoint(x: xPt, y: yPt),
                mouseButton: .left
            ) {
                applyStylusMetadata(ev, contact: stylusContact)
                ev.post(tap: .cghidEventTap)
            }
        case .mouseDown(let xPt, let yPt, let btn):
            let mType: CGEventType = btn == 2 ? .rightMouseDown : .leftMouseDown
            let mBtn: CGMouseButton = btn == 2 ? .right : .left
            if let ev = CGEvent(
                mouseEventSource: eventSource,
                mouseType: mType,
                mouseCursorPosition: CGPoint(x: xPt, y: yPt),
                mouseButton: mBtn
            ) {
                applyStylusMetadata(ev, contact: stylusContact)
                ev.post(tap: .cghidEventTap)
            }
        case .mouseDrag(let xPt, let yPt):
            if let ev = CGEvent(
                mouseEventSource: eventSource,
                mouseType: .leftMouseDragged,
                mouseCursorPosition: CGPoint(x: xPt, y: yPt),
                mouseButton: .left
            ) {
                applyStylusMetadata(ev, contact: stylusContact)
                ev.post(tap: .cghidEventTap)
            }
        case .mouseUp(let xPt, let yPt, let btn):
            let mType: CGEventType = btn == 2 ? .rightMouseUp : .leftMouseUp
            let mBtn: CGMouseButton = btn == 2 ? .right : .left
            if let ev = CGEvent(
                mouseEventSource: eventSource,
                mouseType: mType,
                mouseCursorPosition: CGPoint(x: xPt, y: yPt),
                mouseButton: mBtn
            ) {
                applyStylusMetadata(ev, contact: stylusContact)
                ev.post(tap: .cghidEventTap)
            }
        case .scrollPixel(let xPt, let yPt, let dx, let dy):
            if let ev = CGEvent(
                scrollWheelEvent2Source: eventSource,
                units: .pixel,
                wheelCount: 2,
                wheel1: Int32(dy.rounded()),
                wheel2: Int32(dx.rounded()),
                wheel3: 0
            ) {
                ev.location = CGPoint(x: xPt, y: yPt)
                ev.post(tap: .cghidEventTap)
            }
        case .zoomStep(let zoomIn):
            let vk: CGKeyCode = zoomIn ? 0x18 : 0x1B // '=' (+) or '-'
            if let down = CGEvent(keyboardEventSource: eventSource, virtualKey: vk, keyDown: true),
                let up = CGEvent(keyboardEventSource: eventSource, virtualKey: vk, keyDown: false)
            {
                down.flags = .maskCommand
                up.flags = .maskCommand
                down.post(tap: .cghidEventTap)
                up.post(tap: .cghidEventTap)
            }
        }
    }

    private func applyStylusMetadata(_ ev: CGEvent, contact: SilliconTouchContactInput?) {
        guard let c = contact else { return }
        ev.setDoubleValueField(.tabletEventPointPressure, value: max(0.0, min(1.0, c.pressure)))
        if let alt = c.altitudeRad {
            let azi = c.azimuthRad ?? 0.0
            let tiltMag = max(0.0, min(1.0, ((.pi * 0.5) - alt) / (.pi * 0.5)))
            ev.setDoubleValueField(.tabletEventTiltX, value: cos(azi) * tiltMag)
            ev.setDoubleValueField(.tabletEventTiltY, value: sin(azi) * tiltMag)
        }
    }
}
