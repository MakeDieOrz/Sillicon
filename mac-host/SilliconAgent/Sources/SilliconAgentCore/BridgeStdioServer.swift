// SPDX-License-Identifier: Apache-2.0 OR LicenseRef-Sillicon-Commercial
import Darwin
import Foundation

private struct BridgeCommand: Decodable {
    let cmd: String
    let windowId: UInt32?
    let widthPx: UInt32?
    let heightPx: UInt32?
    let fps: UInt32?
    let preferHevc: Bool?
    let prefer444: Bool?
    let widthPt: Double?
    let heightPt: Double?
    let app: String?
    let kind: String?
    let xNorm: Double?
    let yNorm: Double?
    let button: UInt8?
    let deltaX: Double?
    let deltaY: Double?
    let bundleId: String?
    let hidUsage: UInt16?
    let pressed: Bool?
    let remapCtrlToCmd: Bool?
    let text: String?
    let preferAacEld: Bool?
    let sequence: UInt64?
    let path: String?
    let enabled: Bool?
    let hiDPI: Bool?
    let displayIndex: Int?
    let uMin: Double?
    let vMin: Double?
    let uMax: Double?
    let vMax: Double?
    let menuPath: [String]?
    let tier: String?
    let contacts: [SilliconTouchContactInput]?
}

private struct BridgeMenuBarPayload: Encodable {
    let windowId: UInt32
    let bundleId: String
    let items: [MenuItemNode]
}

private struct BridgeImeCaretPayload: Encodable {
    let windowId: UInt32
    let x: Double
    let y: Double
    let w: Double
    let h: Double
}

private struct BridgeTitlebarHitsPayload: Encodable {
    let windowId: UInt32
    let topBarHeightPt: Double
    let rects: [HitRectPt]
}

private struct BridgeWindowListPayload: Encodable {
    let hostName: String
    let windows: [DiscoveredStandardWindow]
}

private struct BridgeClipboardPayload: Encodable {
    let sequence: UInt64
    let text: String?
    let imageBytes: UInt64?
    let mimeTypes: [String]
}

private struct BridgePopupDeltaPayload: Encodable {
    let popupId: UInt32
    let parentId: UInt32
    let relX: Double
    let relY: Double
    let width: Double
    let height: Double
    let visible: Bool
}

/// Framed stdin/stdout RPC & live video/audio multiplexer invoked by the Rust Host Server (`sillicon-agent --bridge-stdio`).
///
/// Outbound stdout frame envelope:
/// `[0..2]: "SB"` (`0x53 0x42`)
/// `[2]:    kind (0x01=windows JSON, 0x02=binary Annex-B video frame, 0x03=clipboard JSON, 0x04=error JSON, 0x05=cursor JSON, 0x06=audio packet, 0x07=clipboard PNG, 0x08=popup delta JSON, 0x09=virtual display JSON, 0x0A=app icon RGBA, 0x0B=menu bar JSON, 0x0C=touch status JSON, 0x0D=ime caret JSON, 0x0E=titlebar hits JSON)`
/// `[3..7]: payload length (u32 big-endian)`
/// `[7..]:  payload bytes`
public final class BridgeStdioServer: @unchecked Sendable {
    private let stdoutQueue = DispatchQueue(label: "com.sillicon.bridge-stdout")
    private let cursorQueue = DispatchQueue(label: "com.sillicon.cursor-poll")
    private let auxQueue = DispatchQueue(label: "com.sillicon.aux-poll")
    private let encodersLock = NSLock()
    private var encoders: [UInt32: LiveWindowCaptureEncoder] = [:]
    private var windowStreamUsesHevc: [UInt32: Bool] = [:]
    private var windowStreamUsesChroma444: [UInt32: Bool] = [:]
    private var activePopups: [UInt32: DiscoveredOverflowPopup] = [:]
    private var audioStreamer: SystemAudioCaptureStreamer?
    private var cursorTimer: DispatchSourceTimer?
    private var popupTimer: DispatchSourceTimer?
    private var clipboardTimer: DispatchSourceTimer?
    private var lastCursorKind: UInt8 = 0
    private var lastSeenClipboardSeq: Int = -1
    private var ignoreClipboardSeq: Int = -1
    private var cachedClipboardPng: (seq: UInt64, data: Data)?
    private var appIconCache: [String: (width: Int, height: Int, rgba: Data)] = [:]
    private var lastCaretEmitNs: UInt64 = 0
    private var lastCaretRect: HitRectPt?
    private let jsonEncoder = JSONEncoder()
    private let jsonDecoder = JSONDecoder()

    public init() {}

    public func runLoop() {
        Darwin.signal(SIGPIPE, SIG_IGN)
        let stdinHandle = FileHandle.standardInput
        var buffer = Data()

        // Push initial window catalog, touch status & start clipboard polling immediately on startup.
        emitWindowsCatalog()
        emitTouchStatus(requestedTier: nil)
        ensureClipboardPollRunning()

        while true {
            let chunk = stdinHandle.availableData
            if chunk.isEmpty {
                break
            }
            buffer.append(chunk)
            var commands: [BridgeCommand] = []
            while let nlIndex = buffer.firstIndex(of: 0x0A) {
                let lineData = buffer[..<nlIndex]
                buffer.removeSubrange(...nlIndex)
                let trimmed =
                    String(data: lineData, encoding: .utf8)?
                    .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                if trimmed.isEmpty { continue }
                guard let data = trimmed.data(using: .utf8),
                    let cmd = try? jsonDecoder.decode(BridgeCommand.self, from: data)
                else {
                    emitError("invalid JSON command")
                    continue
                }
                if cmd.cmd == "mouse" && (cmd.kind ?? "move") == "move",
                    let prev = commands.last,
                    prev.cmd == "mouse" && (prev.kind ?? "move") == "move" && prev.windowId == cmd.windowId
                {
                    // Coalesce burst mouse-move packets so stdin never falls behind real-time clicks.
                    commands[commands.count - 1] = cmd
                } else {
                    commands.append(cmd)
                }
            }
            for cmd in commands {
                if handleCommand(cmd) {
                    stopAllStreams()
                    return
                }
            }
        }
        stopAllStreams()
    }

    private func handleCommand(_ cmd: BridgeCommand) -> Bool {

        switch cmd.cmd {
        case "list_windows":
            emitWindowsCatalog()
        case "start_stream":
            guard let windowId = cmd.windowId else {
                emitError("start_stream requires windowId")
                return false
            }
            let width = cmd.widthPx ?? 1280
            let height = cmd.heightPx ?? 800
            let fps = cmd.fps ?? 30
            let preferHevc = cmd.preferHevc ?? false
            let prefer444 = cmd.prefer444 ?? false
            startStream(
                windowId: windowId, widthPx: width, heightPx: height, fps: fps,
                useHevc: preferHevc, use444: prefer444)
        case "stop_stream":
            if let windowId = cmd.windowId {
                stopStream(windowId: windowId)
            }
        case "resize_window":
            if let windowId = cmd.windowId, let widthPt = cmd.widthPt, let heightPt = cmd.heightPt {
                _ = InputInjector.resizeWindow(windowId: windowId, widthPt: widthPt, heightPt: heightPt)
                encodersLock.lock()
                let existing = encoders[windowId]
                encodersLock.unlock()
                existing?.updateCaptureResolution(widthPt: widthPt, heightPt: heightPt)
                stdoutQueue.asyncAfter(deadline: .now() + .milliseconds(200)) { [weak self] in
                    self?.emitWindowsCatalog()
                }
            }
        case "close_window":
            if let windowId = cmd.windowId {
                _ = InputInjector.closeWindow(windowId: windowId)
                stopStream(windowId: windowId)
                stdoutQueue.asyncAfter(deadline: .now() + .milliseconds(250)) { [weak self] in
                    self?.emitWindowsCatalog()
                }
            }
        case "launch_app":
            if let appName = cmd.app {
                if !InputInjector.launchApp(nameOrBundle: appName) {
                    emitError("failed to launch app: \(appName)")
                } else {
                    stdoutQueue.asyncAfter(deadline: .now() + .milliseconds(600)) { [weak self] in
                        self?.emitWindowsCatalog()
                    }
                    stdoutQueue.asyncAfter(deadline: .now() + .milliseconds(1500)) { [weak self] in
                        self?.emitWindowsCatalog()
                    }
                }
            }
        case "force_keyframe":
            if let windowId = cmd.windowId {
                encodersLock.lock()
                let existing = encoders[windowId]
                encodersLock.unlock()
                existing?.requestKeyframe()
            }
        case "release_modifiers":
            InputInjector.resetHeldModifiers()
        case "mouse":
            if let windowId = cmd.windowId {
                InputInjector.postWindowMouseAction(
                    windowId: windowId,
                    kind: cmd.kind ?? "move",
                    xNorm: cmd.xNorm ?? 0.5,
                    yNorm: cmd.yNorm ?? 0.5,
                    button: cmd.button ?? 1,
                    deltaX: cmd.deltaX ?? 0.0,
                    deltaY: cmd.deltaY ?? 0.0
                )
                if cmd.kind == "up" {
                    maybeEmitCaretRect(windowId: windowId)
                }
            }
        case "key":
            if let windowId = cmd.windowId, let hidUsage = cmd.hidUsage {
                InputInjector.postKeyEvent(
                    windowId: windowId,
                    targetBundleId: cmd.bundleId ?? "",
                    hidUsageCode: hidUsage,
                    pressed: cmd.pressed ?? true,
                    remapCtrlToCmd: cmd.remapCtrlToCmd ?? true
                )
                if cmd.pressed == false {
                    maybeEmitCaretRect(windowId: windowId)
                }
            }
        case "unicode_text":
            if let windowId = cmd.windowId, let text = cmd.text {
                InputInjector.postUnicodeText(windowId: windowId, text: text)
                maybeEmitCaretRect(windowId: windowId)
            }
        case "multitouch":
            if let windowId = cmd.windowId, let contacts = cmd.contacts {
                TouchInputDispatcher.shared.dispatch(
                    windowId: windowId,
                    tier: cmd.tier,
                    contacts: contacts
                )
            }
        case "touch_status":
            emitTouchStatus(requestedTier: cmd.tier)
        case "get_menu_bar":
            let windowId = cmd.windowId ?? 0
            let (bundleId, items) = AccessibilityInspector.serializeLazyMenuBar(windowId: windowId)
            let payload = BridgeMenuBarPayload(windowId: windowId, bundleId: bundleId, items: items)
            if let json = try? jsonEncoder.encode(payload) {
                writeFrame(kind: 0x0B, payload: json)
            }
        case "invoke_menu_item":
            if let windowId = cmd.windowId, let menuPath = cmd.menuPath, !menuPath.isEmpty {
                if !AccessibilityInspector.invokeMenuPath(windowId: windowId, path: menuPath) {
                    emitError("failed to invoke menu path: \(menuPath.joined(separator: " > "))")
                }
            }
        case "get_titlebar_hits":
            if let windowId = cmd.windowId {
                emitTitlebarHits(windowId: windowId)
            }
        case "set_clipboard":
            if let text = cmd.text {
                let seq = InputInjector.writeClipboardTextReturningSeq(text)
                encodersLock.lock()
                ignoreClipboardSeq = seq
                lastSeenClipboardSeq = seq
                encodersLock.unlock()
            }
        case "get_clipboard":
            emitClipboardSnapshot(force: true)
        case "pull_clipboard_image":
            let reqSeq = cmd.sequence ?? 0
            encodersLock.lock()
            let cached = cachedClipboardPng
            encodersLock.unlock()
            if let cached, cached.data.count > 0 {
                var pkt = Data(capacity: 8 + cached.data.count)
                var sBE = (reqSeq > 0 ? reqSeq : cached.seq).bigEndian
                withUnsafeBytes(of: &sBE) { pkt.append(contentsOf: $0) }
                pkt.append(cached.data)
                writeFrame(kind: 0x07, payload: pkt)
            } else {
                let snap = InputInjector.readClipboardSnapshot()
                if let png = snap.pngData, !png.isEmpty {
                    var pkt = Data(capacity: 8 + png.count)
                    var sBE = (reqSeq > 0 ? reqSeq : UInt64(max(0, snap.changeCount))).bigEndian
                    withUnsafeBytes(of: &sBE) { pkt.append(contentsOf: $0) }
                    pkt.append(png)
                    writeFrame(kind: 0x07, payload: pkt)
                }
            }
        case "set_clipboard_image":
            if let path = cmd.path, let data = try? Data(contentsOf: URL(fileURLWithPath: path)) {
                let seq = InputInjector.writeClipboardImagePng(data)
                encodersLock.lock()
                ignoreClipboardSeq = seq
                lastSeenClipboardSeq = seq
                encodersLock.unlock()
                try? FileManager.default.removeItem(atPath: path)
            }
        case "file_dropped":
            if let path = cmd.path {
                InputInjector.finalizeDroppedFile(path: path, windowId: cmd.windowId ?? 0)
            }
        case "start_audio":
            startAudio(preferAacEld: cmd.preferAacEld ?? true)
        case "stop_audio":
            stopAudio()
        case "get_app_icon":
            if let bid = cmd.bundleId, !bid.isEmpty {
                emitAppIcon(bundleId: bid)
            }
        case "enable_virtual_display":
            let enabled = cmd.enabled ?? true
            if enabled {
                let w = cmd.widthPx ?? 3840
                let h = cmd.heightPx ?? 2160
                let hi = cmd.hiDPI ?? true
                if let info = VirtualDisplayManager.shared.enableDisplay(
                    index: cmd.displayIndex ?? 0, widthPx: w, heightPx: h, hiDPI: hi)
                {
                    if let json = try? jsonEncoder.encode(info) {
                        writeFrame(kind: 0x09, payload: json)
                    }
                    emitWindowsCatalog()
                } else {
                    let info = VirtualDisplayManager.shared.currentInfo(index: cmd.displayIndex ?? 0)
                    if let json = try? jsonEncoder.encode(info) {
                        writeFrame(kind: 0x09, payload: json)
                    }
                    emitError("failed to enable CGVirtualDisplay")
                }
            } else {
                VirtualDisplayManager.shared.disableAll()
                let info = VirtualDisplayManager.shared.currentInfo(index: cmd.displayIndex ?? 0)
                if let json = try? jsonEncoder.encode(info) {
                    writeFrame(kind: 0x09, payload: json)
                }
            }
        case "tile_slot":
            if let wid = cmd.windowId,
                let u0 = cmd.uMin, let v0 = cmd.vMin, let u1 = cmd.uMax, let v1 = cmd.vMax
            {
                _ = VirtualDisplayManager.shared.tileWindowToSlot(
                    windowId: wid,
                    displayIndex: cmd.displayIndex ?? 0,
                    uMin: u0,
                    vMin: v0,
                    uMax: u1,
                    vMax: v1
                )
            }
        case "shutdown":
            stopAudio()
            stopClipboardPoll()
            VirtualDisplayManager.shared.disableAll()
            return true
        default:
            emitError("unknown command: \(cmd.cmd)")
        }
        return false
    }

    private func emitWindowsCatalog() {
        let windows = StandardWindowEnumerator.enumerateOnScreenStandardWindows()
        let hostName = Host.current().localizedName ?? ProcessInfo.processInfo.hostName
        let payload = BridgeWindowListPayload(hostName: hostName, windows: windows)
        if let json = try? jsonEncoder.encode(payload) {
            writeFrame(kind: 0x01, payload: json)
        }
    }

    private func startStream(
        windowId: UInt32, widthPx: UInt32, heightPx: UInt32, fps: UInt32, useHevc: Bool,
        use444: Bool, isPopup: Bool = false
    ) {
        encodersLock.lock()
        if let existing = encoders[windowId] {
            encodersLock.unlock()
            existing.requestKeyframe()
            return
        }
        encodersLock.unlock()
        do {
            let encoder = try LiveWindowCaptureEncoder(
                windowId: windowId,
                widthPx: widthPx,
                heightPx: heightPx,
                fps: fps,
                useHevc: useHevc,
                use444: use444
            ) { [weak self] sample in
                guard let self else { return }
                var framePacket = Data(capacity: 18 + sample.annexBData.count)
                var windowIdBE = windowId.bigEndian
                var ptsUsBE = sample.ptsUs.bigEndian
                var widthPxBE = UInt16(min(sample.widthPx, 65535)).bigEndian
                var heightPxBE = UInt16(min(sample.heightPx, 65535)).bigEndian
                let flags: UInt8 =
                    (sample.isKeyframe ? 0x01 : 0x00)
                    | (sample.isHevc ? 0x02 : 0x00)
                    | (sample.is444 ? 0x04 : 0x00)
                withUnsafeBytes(of: &windowIdBE) { framePacket.append(contentsOf: $0) }
                withUnsafeBytes(of: &ptsUsBE) { framePacket.append(contentsOf: $0) }
                framePacket.append(flags)
                framePacket.append(0)
                withUnsafeBytes(of: &widthPxBE) { framePacket.append(contentsOf: $0) }
                withUnsafeBytes(of: &heightPxBE) { framePacket.append(contentsOf: $0) }
                framePacket.append(sample.annexBData)
                self.writeFrame(kind: 0x02, payload: framePacket)
            }

            encodersLock.lock()
            encoders[windowId] = encoder
            if !isPopup {
                windowStreamUsesHevc[windowId] = useHevc
                windowStreamUsesChroma444[windowId] = use444
            }
            encodersLock.unlock()
            encoder.start()
            ensureCursorPollRunning()
            if !isPopup {
                ensurePopupPollRunning()
            }
        } catch {
            emitError("failed to start window stream windowId=\(windowId): \(error)")
        }
    }

    private func stopStream(windowId: UInt32) {
        encodersLock.lock()
        let existing = encoders.removeValue(forKey: windowId)
        windowStreamUsesHevc.removeValue(forKey: windowId)
        windowStreamUsesChroma444.removeValue(forKey: windowId)
        let popupsToStop = activePopups.filter { $0.value.parentId == windowId }.map { $0.key }
        for popupWindowId in popupsToStop {
            activePopups.removeValue(forKey: popupWindowId)
        }
        let isEmpty = encoders.isEmpty
        encodersLock.unlock()
        existing?.stop()
        for popupWindowId in popupsToStop {
            stopStream(windowId: popupWindowId)
            emitPopupDelta(
                DiscoveredOverflowPopup(
                    popupId: popupWindowId, parentId: windowId, relX: 0, relY: 0, width: 0, height: 0),
                visible: false)
        }
        if isEmpty {
            stopCursorPoll()
            stopPopupPoll()
        }
    }

    private func stopAllStreams() {
        encodersLock.lock()
        let allEncoders = Array(encoders.values)
        encoders.removeAll()
        windowStreamUsesHevc.removeAll()
        windowStreamUsesChroma444.removeAll()
        activePopups.removeAll()
        encodersLock.unlock()
        stopCursorPoll()
        stopPopupPoll()
        stopAudio()
        stopClipboardPoll()
        VirtualDisplayManager.shared.disableAll()
        for encoder in allEncoders {
            encoder.stop()
        }
    }

    private func startAudio(preferAacEld: Bool) {
        encodersLock.lock()
        if audioStreamer != nil {
            encodersLock.unlock()
            return
        }
        let streamer = SystemAudioCaptureStreamer(preferAacEld: preferAacEld) { [weak self] sample in
            self?.emitAudioSample(sample)
        }
        audioStreamer = streamer
        encodersLock.unlock()
        streamer.start()
    }

    private func stopAudio() {
        encodersLock.lock()
        let activeStreamer = audioStreamer
        audioStreamer = nil
        encodersLock.unlock()
        activeStreamer?.stop()
    }

    private func emitAudioSample(_ sample: RawAudioSample) {
        let cookieLen = min(sample.magicCookie.count, Int(UInt16.max))
        var framePacket = Data(capacity: 16 + cookieLen + sample.payload.count)
        var ptsUsBE = sample.ptsUs.bigEndian
        var sampleRateHzBE = sample.sampleRateHz.bigEndian
        var magicCookieLenBE = UInt16(cookieLen).bigEndian
        withUnsafeBytes(of: &ptsUsBE) { framePacket.append(contentsOf: $0) }
        framePacket.append(sample.codec)
        framePacket.append(sample.channels)
        withUnsafeBytes(of: &sampleRateHzBE) { framePacket.append(contentsOf: $0) }
        withUnsafeBytes(of: &magicCookieLenBE) { framePacket.append(contentsOf: $0) }
        if cookieLen > 0 {
            framePacket.append(sample.magicCookie.prefix(cookieLen))
        }
        framePacket.append(sample.payload)
        writeFrame(kind: 0x06, payload: framePacket)
    }

    private func emitAppIcon(bundleId: String) {
        encodersLock.lock()
        let cached = appIconCache[bundleId]
        encodersLock.unlock()

        let resolved: (width: Int, height: Int, rgba: Data)? =
            cached ?? StandardWindowEnumerator.extractAppIconRgba(bundleId: bundleId, sizePx: 48)
        guard let icon = resolved else { return }

        if cached == nil {
            encodersLock.lock()
            appIconCache[bundleId] = icon
            encodersLock.unlock()
        }

        let bundleBytes = Data(bundleId.utf8)
        let bundleLen = min(bundleBytes.count, Int(UInt16.max))
        var framePacket = Data(capacity: 6 + bundleLen + icon.rgba.count)
        var bundleIdLenBE = UInt16(bundleLen).bigEndian
        var widthPxBE = UInt16(icon.width).bigEndian
        var heightPxBE = UInt16(icon.height).bigEndian
        withUnsafeBytes(of: &bundleIdLenBE) { framePacket.append(contentsOf: $0) }
        framePacket.append(bundleBytes.prefix(bundleLen))
        withUnsafeBytes(of: &widthPxBE) { framePacket.append(contentsOf: $0) }
        withUnsafeBytes(of: &heightPxBE) { framePacket.append(contentsOf: $0) }
        framePacket.append(icon.rgba)
        writeFrame(kind: 0x0A, payload: framePacket)
    }

    private func emitPopupDelta(_ popup: DiscoveredOverflowPopup, visible: Bool) {
        let payload = BridgePopupDeltaPayload(
            popupId: popup.popupId,
            parentId: popup.parentId,
            relX: popup.relX,
            relY: popup.relY,
            width: popup.width,
            height: popup.height,
            visible: visible
        )
        if let json = try? jsonEncoder.encode(payload) {
            writeFrame(kind: 0x08, payload: json)
        }
    }

    private func ensurePopupPollRunning() {
        auxQueue.async { [weak self] in
            guard let self, self.popupTimer == nil else { return }
            let timer = DispatchSource.makeTimerSource(queue: self.auxQueue)
            timer.schedule(deadline: .now() + .milliseconds(120), repeating: .milliseconds(120))
            timer.setEventHandler { [weak self] in
                guard let self else { return }
                self.encodersLock.lock()
                let parentWindowIds = Array(self.windowStreamUsesHevc.keys)
                let windowHevcModeById = self.windowStreamUsesHevc
                let windowChroma444ModeById = self.windowStreamUsesChroma444
                let previousPopups = self.activePopups
                self.encodersLock.unlock()
                guard !parentWindowIds.isEmpty else { return }

                var currentPopups: [UInt32: DiscoveredOverflowPopup] = [:]
                for parentWindowId in parentWindowIds {
                    for popup in StandardWindowEnumerator.enumerateOverflowPopups(
                        parentWindowId: parentWindowId)
                    {
                        currentPopups[popup.popupId] = popup
                    }
                }

                for (popupWindowId, previousPopup) in previousPopups
                where currentPopups[popupWindowId] == nil {
                    self.encodersLock.lock()
                    self.activePopups.removeValue(forKey: popupWindowId)
                    self.encodersLock.unlock()
                    self.stopStream(windowId: popupWindowId)
                    self.emitPopupDelta(previousPopup, visible: false)
                }

                for (popupWindowId, currentPopup) in currentPopups {
                    let previousPopup = previousPopups[popupWindowId]
                    let changed = previousPopup == nil || previousPopup != currentPopup
                    if changed {
                        self.encodersLock.lock()
                        self.activePopups[popupWindowId] = currentPopup
                        self.encodersLock.unlock()
                        self.emitPopupDelta(currentPopup, visible: true)
                    }
                    if previousPopup == nil {
                        let widthPx = UInt32(max(64.0, (currentPopup.width * 2.0).rounded()))
                        let heightPx = UInt32(max(64.0, (currentPopup.height * 2.0).rounded()))
                        self.startStream(
                            windowId: popupWindowId,
                            widthPx: widthPx,
                            heightPx: heightPx,
                            fps: 30,
                            useHevc: windowHevcModeById[currentPopup.parentId] ?? false,
                            use444: windowChroma444ModeById[currentPopup.parentId] ?? false,
                            isPopup: true
                        )
                    }
                }
            }
            self.popupTimer = timer
            timer.resume()
        }
    }

    private func stopPopupPoll() {
        auxQueue.async { [weak self] in
            self?.popupTimer?.cancel()
            self?.popupTimer = nil
        }
    }

    private func ensureClipboardPollRunning() {
        auxQueue.async { [weak self] in
            guard let self, self.clipboardTimer == nil else { return }
            let timer = DispatchSource.makeTimerSource(queue: self.auxQueue)
            timer.schedule(deadline: .now() + .milliseconds(400), repeating: .milliseconds(400))
            timer.setEventHandler { [weak self] in
                self?.emitClipboardSnapshot(force: false)
            }
            self.clipboardTimer = timer
            timer.resume()
        }
    }

    private func stopClipboardPoll() {
        auxQueue.async { [weak self] in
            self?.clipboardTimer?.cancel()
            self?.clipboardTimer = nil
        }
    }

    private func emitClipboardSnapshot(force: Bool) {
        let snap = InputInjector.readClipboardSnapshot()
        encodersLock.lock()
        let sameAsLast = (snap.changeCount == lastSeenClipboardSeq)
        let isEcho = (!force && snap.changeCount == ignoreClipboardSeq)
        if !force && (sameAsLast || isEcho) {
            encodersLock.unlock()
            return
        }
        lastSeenClipboardSeq = snap.changeCount
        let uSeq = UInt64(max(0, snap.changeCount))
        if let png = snap.pngData, !png.isEmpty {
            cachedClipboardPng = (uSeq, png)
        } else {
            cachedClipboardPng = nil
        }
        encodersLock.unlock()

        var mimes: [String] = []
        if let t = snap.text, !t.isEmpty {
            mimes.append("text/plain")
        }
        let imgLen = snap.pngData.map { UInt64($0.count) }
        if imgLen != nil {
            mimes.append("image/png")
        }
        if !force && mimes.isEmpty {
            return
        }
        let payload = BridgeClipboardPayload(
            sequence: uSeq,
            text: snap.text,
            imageBytes: imgLen,
            mimeTypes: mimes
        )
        if let json = try? jsonEncoder.encode(payload) {
            writeFrame(kind: 0x03, payload: json)
        }
    }

    private func ensureCursorPollRunning() {
        cursorQueue.async { [weak self] in
            guard let self, self.cursorTimer == nil else { return }
            let timer = DispatchSource.makeTimerSource(queue: self.cursorQueue)
            timer.schedule(deadline: .now() + .milliseconds(100), repeating: .milliseconds(100))
            timer.setEventHandler { [weak self] in
                guard let self else { return }
                self.encodersLock.lock()
                let activeWids = Array(self.encoders.keys)
                self.encodersLock.unlock()
                guard !activeWids.isEmpty else { return }

                let kind = InputInjector.currentSystemCursorKind()
                if kind != self.lastCursorKind {
                    self.lastCursorKind = kind
                    for wid in activeWids {
                        if let json = try? self.jsonEncoder.encode(
                            ["windowId": Int(wid), "cursor": Int(kind)])
                        {
                            self.writeFrame(kind: 0x05, payload: json)
                        }
                    }
                }
            }
            self.cursorTimer = timer
            timer.resume()
        }
    }

    private func stopCursorPoll() {
        cursorQueue.async { [weak self] in
            self?.cursorTimer?.cancel()
            self?.cursorTimer = nil
        }
    }

    private func emitError(_ message: String) {
        if let json = try? jsonEncoder.encode(["error": message]) {
            writeFrame(kind: 0x04, payload: json)
        }
    }

    private func emitTouchStatus(requestedTier: String?) {
        let status = TouchInputDispatcher.shared.currentStatus(requestedTier: requestedTier)
        if let json = try? jsonEncoder.encode(status) {
            writeFrame(kind: 0x0C, payload: json)
        }
    }

    private func emitTitlebarHits(windowId: UInt32) {
        if let snap = AccessibilityInspector.inspectWindowTopBar(windowId: windowId) {
            let payload = BridgeTitlebarHitsPayload(
                windowId: windowId,
                topBarHeightPt: snap.topBarHeightPt,
                rects: snap.interactiveHitRects
            )
            if let json = try? jsonEncoder.encode(payload) {
                writeFrame(kind: 0x0E, payload: json)
            }
        }
    }

    private func maybeEmitCaretRect(windowId: UInt32) {
        let nowNs = DispatchTime.now().uptimeNanoseconds
        encodersLock.lock()
        let tooSoon = (nowNs > lastCaretEmitNs && (nowNs - lastCaretEmitNs) < 120_000_000)
        encodersLock.unlock()
        if tooSoon { return }

        guard let rect = AccessibilityInspector.focusedCaretRectNormalized(windowId: windowId) else {
            return
        }
        encodersLock.lock()
        let unchanged = (lastCaretRect == rect)
        if !unchanged {
            lastCaretEmitNs = nowNs
            lastCaretRect = rect
        }
        encodersLock.unlock()
        if unchanged { return }

        let payload = BridgeImeCaretPayload(
            windowId: windowId,
            x: rect.x,
            y: rect.y,
            w: rect.width,
            h: rect.height
        )
        if let json = try? jsonEncoder.encode(payload) {
            writeFrame(kind: 0x0D, payload: json)
        }
    }

    private func writeFrame(kind: UInt8, payload: Data) {
        stdoutQueue.sync {
            var header = Data(capacity: 7)
            header.append(0x53) // 'S'
            header.append(0x42) // 'B'
            header.append(kind)
            var lenBE = UInt32(payload.count).bigEndian
            withUnsafeBytes(of: &lenBE) { header.append(contentsOf: $0) }
            try? FileHandle.standardOutput.write(contentsOf: header)
            if !payload.isEmpty {
                try? FileHandle.standardOutput.write(contentsOf: payload)
            }
        }
    }
}
