// SPDX-License-Identifier: Apache-2.0 OR LicenseRef-Sillicon-Commercial
import AppKit
import Foundation
import Observation
import SwiftUI

/// Pure formatting utilities for 6-digit Sillicon pairing codes.
public enum PairingCodeFormatter: Sendable {
    /// Extracts ASCII digits from a raw pairing code (e.g. "742-918" -> "742918").
    public static func normalizedDigits(_ rawCode: String) -> String {
        rawCode.filter { $0.isASCII && $0.isNumber }
    }

    /// Formats a pairing code into crisp 3 + 3 tabular groups (e.g. "482-913" -> "482 913").
    public static func formatThreeByThree(_ rawCode: String) -> String {
        let digits = normalizedDigits(rawCode)
        guard !digits.isEmpty else {
            return rawCode.trimmingCharacters(in: .whitespacesAndNewlines)
        }
        guard digits.count > 3 else {
            return digits
        }

        var groups: [Substring] = []
        var index = digits.startIndex
        while index < digits.endIndex {
            let next = digits.index(index, offsetBy: 3, limitedBy: digits.endIndex) ?? digits.endIndex
            groups.append(digits[index..<next])
            index = next
        }
        return groups.joined(separator: " ")
    }

    /// Returns the clipboard-ready string (plain digits when available).
    public static func clipboardString(_ rawCode: String) -> String {
        let digits = normalizedDigits(rawCode)
        return digits.isEmpty ? rawCode.trimmingCharacters(in: .whitespacesAndNewlines) : digits
    }
}

/// High-level client connection summary displayed in the menu bar popover.
public enum MenuBarClientStatus: Equatable, Sendable {
    case stopped
    case waiting(availableWindowCount: Int)
    case connected(clientName: String, sharedWindowCount: Int)
}

/// Observable state model backing the native macOS Control Center–style menu bar popover.
@Observable
@MainActor
public final class MenuBarHostState {
    public let hostName: String
    public let tcpPort: UInt16
    public var rawPairingCode: String
    public var isSharingEnabled: Bool
    public var availableWindowCount: Int
    public var connectedClientName: String?
    public var connectedWindowCount: Int
    public var copiedConfirmationVisible: Bool = false

    public init(
        hostName: String,
        tcpPort: UInt16,
        pairingCode: String,
        isSharingEnabled: Bool = true,
        availableWindowCount: Int = 0,
        connectedClientName: String? = nil,
        connectedWindowCount: Int = 0
    ) {
        self.hostName = hostName
        self.tcpPort = tcpPort
        self.rawPairingCode = pairingCode
        self.isSharingEnabled = isSharingEnabled
        self.availableWindowCount = max(0, availableWindowCount)
        self.connectedClientName = connectedClientName
        self.connectedWindowCount = max(0, connectedWindowCount)
    }

    public var formattedPairingCode: String {
        PairingCodeFormatter.formatThreeByThree(rawPairingCode)
    }

    public var clipboardPairingCode: String {
        PairingCodeFormatter.clipboardString(rawPairingCode)
    }

    public var sharingSubtitle: String {
        isSharingEnabled ? "共享中" : "已关闭"
    }

    public var statusItemToolTip: String {
        isSharingEnabled ? "Sillicon · 共享中" : "Sillicon · 已关闭"
    }

    public var clientStatus: MenuBarClientStatus {
        guard isSharingEnabled else {
            return .stopped
        }
        if let name = connectedClientName?.trimmingCharacters(in: .whitespacesAndNewlines),
            !name.isEmpty
        {
            return .connected(clientName: name, sharedWindowCount: max(0, connectedWindowCount))
        }
        return .waiting(availableWindowCount: max(0, availableWindowCount))
    }

    public var clientStatusTitle: String {
        switch clientStatus {
        case .stopped:
            return "已关闭"
        case .waiting:
            return "等待连接"
        case .connected(let clientName, _):
            return clientName
        }
    }

    public var clientStatusDetail: String? {
        switch clientStatus {
        case .stopped:
            return nil
        case .waiting(let availableWindowCount):
            return availableWindowCount > 0 ? "\(availableWindowCount) 个窗口" : nil
        case .connected(_, let sharedWindowCount):
            return "\(sharedWindowCount) 个窗口"
        }
    }

    public func setSharingEnabled(_ enabled: Bool) {
        isSharingEnabled = enabled
        if !enabled {
            connectedClientName = nil
            connectedWindowCount = 0
        }
    }

    public func updateAvailableWindowCount(_ count: Int) {
        availableWindowCount = max(0, count)
    }

    public func updateConnectedClient(name: String?, windowCount: Int) {
        let trimmed = name?.trimmingCharacters(in: .whitespacesAndNewlines)
        connectedClientName = (trimmed?.isEmpty == false) ? trimmed : nil
        connectedWindowCount = max(0, windowCount)
    }
}

enum MenuBarPopoverMetrics {
    static let popoverWidth: CGFloat = 300
    static let outerPadding: CGFloat = 10
    static let cardCornerRadius: CGFloat = 10
    static let cardHorizontalPadding: CGFloat = 12
    static let cardVerticalPadding: CGFloat = 10
    static let moduleSpacing: CGFloat = 8
    static let menuRowCornerRadius: CGFloat = 6
}

/// Native macOS Control Center–style Menu Bar Host agent powered by NSStatusItem + NSPopover + SwiftUI.
@MainActor
public final class MenuBarHostRunner: NSObject, NSApplicationDelegate, NSPopoverDelegate, NetServiceDelegate {
    private let tcpPort: UInt16
    private let pairingCode: String
    private let hostName: String

    public let state: MenuBarHostState

    private var spawnDaemonIfStandalone = false
    private var statusItem: NSStatusItem?
    private var popover: NSPopover?
    private var netService: NetService?
    private var daemonProcess: Process?
    private var copyResetTask: Task<Void, Never>?

    public init(tcpPort: UInt16, pairingCode: String, hostName: String) {
        self.tcpPort = tcpPort
        self.pairingCode = pairingCode
        self.hostName = hostName
        self.state = MenuBarHostState(
            hostName: hostName,
            tcpPort: tcpPort,
            pairingCode: pairingCode,
            isSharingEnabled: true
        )
        super.init()
    }

    public func run(spawnDaemonIfStandalone: Bool) {
        self.spawnDaemonIfStandalone = spawnDaemonIfStandalone

        let app = NSApplication.shared
        app.delegate = self
        app.setActivationPolicy(.accessory)

        startSharing()
        setupStatusItemAndPopover()

        app.run()
    }

    private func setupStatusItemAndPopover() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        if let button = item.button {
            if let img = NSImage(
                systemSymbolName: "macwindow.on.rectangle",
                accessibilityDescription: "Sillicon"
            ) {
                let config = NSImage.SymbolConfiguration(pointSize: 14, weight: .medium)
                let symbol = img.withSymbolConfiguration(config) ?? img
                symbol.isTemplate = true
                button.image = symbol
                button.imagePosition = .imageOnly
            }
            button.title = ""
            button.toolTip = state.statusItemToolTip
            button.target = self
            button.action = #selector(togglePopover(_:))
            button.sendAction(on: [.leftMouseUp, .rightMouseUp])
        }
        self.statusItem = item

        let popover = NSPopover()
        popover.behavior = .transient
        popover.animates = true
        popover.delegate = self

        let rootView = MenuBarPopoverView(
            state: state,
            onToggleSharing: { [weak self] enabled in
                self?.setSharingEnabled(enabled)
            },
            onCopyCode: { [weak self] in
                self?.copyPairingCode()
            },
            onConnectToMac: { [weak self] in
                self?.openConsoleApp()
            },
            onOpenSillicon: { [weak self] in
                self?.openConsoleApp()
            },
            onOpenSettings: { [weak self] in
                self?.openConsoleApp()
            },
            onQuit: { [weak self] in
                self?.quitHost()
            }
        )
        let hostingController = NSHostingController(rootView: rootView)
        hostingController.sizingOptions = .preferredContentSize
        popover.contentViewController = hostingController
        self.popover = popover
    }

    @objc private func togglePopover(_ sender: Any?) {
        guard let popover, let button = statusItem?.button else {
            return
        }
        if popover.isShown {
            popover.performClose(sender)
        } else {
            refreshWindowCount()
            if let view = popover.contentViewController?.view {
                let fitting = view.fittingSize
                if fitting.height > 0 {
                    popover.contentSize = NSSize(
                        width: MenuBarPopoverMetrics.popoverWidth,
                        height: fitting.height
                    )
                }
            }
            popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
            NSApplication.shared.activate()
            popover.contentViewController?.view.window?.makeKey()
        }
    }

    public func popoverWillShow(_ notification: Notification) {
        refreshWindowCount()
    }

    private func refreshWindowCount() {
        let count = StandardWindowEnumerator.enumerateOnScreenStandardWindows().count
        state.updateAvailableWindowCount(count)
    }

    private func setSharingEnabled(_ enabled: Bool) {
        guard enabled != state.isSharingEnabled else {
            return
        }
        if enabled {
            startSharing()
        } else {
            stopSharing()
        }
    }

    private func startSharing() {
        if spawnDaemonIfStandalone, daemonProcess == nil || !(daemonProcess?.isRunning ?? false) {
            launchHostDaemonCompanionIfPresent()
        }
        startNetServiceAdvertisement()
        state.setSharingEnabled(true)
        statusItem?.button?.toolTip = state.statusItemToolTip
        refreshWindowCount()
    }

    private func stopSharing() {
        stopNetServiceAdvertisement()
        if let proc = daemonProcess, proc.isRunning {
            proc.terminate()
        }
        daemonProcess = nil
        state.setSharingEnabled(false)
        statusItem?.button?.toolTip = state.statusItemToolTip
    }

    private func startNetServiceAdvertisement() {
        guard netService == nil else {
            return
        }
        let service = NetService(
            domain: "local.",
            type: "_sillicon._tcp.",
            name: hostName,
            port: Int32(tcpPort)
        )
        service.delegate = self
        service.publish()
        self.netService = service
    }

    private func stopNetServiceAdvertisement() {
        netService?.stop()
        netService?.delegate = nil
        netService = nil
    }

    private func copyPairingCode() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(state.clipboardPairingCode, forType: .string)

        copyResetTask?.cancel()
        state.copiedConfirmationVisible = true
        copyResetTask = Task { @MainActor [weak self] in
            try? await Task.sleep(for: .milliseconds(1500))
            guard !Task.isCancelled else { return }
            self?.state.copiedConfirmationVisible = false
        }
    }

    private func openConsoleApp() {
        popover?.performClose(nil)

        let appUrl = URL(fileURLWithPath: "/Applications/Sillicon.app")
        if FileManager.default.fileExists(atPath: appUrl.path) {
            let config = NSWorkspace.OpenConfiguration()
            config.activates = true
            NSWorkspace.shared.openApplication(at: appUrl, configuration: config)
            return
        }

        if let runningConsole = NSWorkspace.shared.runningApplications.first(where: { app in
            app.activationPolicy == .regular
                && (app.localizedName == "Sillicon"
                    || app.executableURL?.lastPathComponent == "sillicon")
        }) {
            runningConsole.activate()
            return
        }

        let execUrl = URL(fileURLWithPath: CommandLine.arguments[0])
        let siblingConsole = execUrl.deletingLastPathComponent().appendingPathComponent("sillicon")
        if FileManager.default.isExecutableFile(atPath: siblingConsole.path) {
            let proc = Process()
            proc.executableURL = siblingConsole
            try? proc.run()
        }
    }

    public func applicationWillTerminate(_ notification: Notification) {
        copyResetTask?.cancel()
        popover?.performClose(nil)
        stopSharing()
    }

    private func quitHost() {
        copyResetTask?.cancel()
        popover?.performClose(nil)
        stopSharing()
        NSApplication.shared.terminate(nil)
    }

    private func launchHostDaemonCompanionIfPresent() {
        let execUrl = URL(fileURLWithPath: CommandLine.arguments[0])
        let candidates = [
            execUrl.deletingLastPathComponent().appendingPathComponent("sillicon").path,
            "/Applications/Sillicon.app/Contents/MacOS/sillicon",
        ]
        guard let bin = candidates.first(where: { FileManager.default.isExecutableFile(atPath: $0) })
        else {
            return
        }
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: bin)
        proc.arguments = ["--host-daemon", "--port", "\(tcpPort)", "--pairing-code", pairingCode]
        if (try? proc.run()) != nil {
            self.daemonProcess = proc
        }
    }
}

// MARK: - SwiftUI Control Center Popover

private struct MenuBarPopoverView: View {
    let state: MenuBarHostState
    let onToggleSharing: (Bool) -> Void
    let onCopyCode: () -> Void
    let onConnectToMac: () -> Void
    let onOpenSillicon: () -> Void
    let onOpenSettings: () -> Void
    let onQuit: () -> Void

    @Environment(\.colorScheme) private var colorScheme

    var body: some View {
        VStack(alignment: .leading, spacing: MenuBarPopoverMetrics.moduleSpacing) {
            headerCard
            pairingCodeCard
            clientStatusCard

            popoverDivider
                .padding(.vertical, 2)

            VStack(spacing: 2) {
                PopoverMenuActionRow(title: "连接到 Mac…", shortcut: nil, action: onConnectToMac)
                PopoverMenuActionRow(title: "打开 Sillicon", shortcut: nil, action: onOpenSillicon)
                PopoverMenuActionRow(title: "设置…", shortcut: "⌘,", action: onOpenSettings)
                    .keyboardShortcut(",", modifiers: .command)

                popoverDivider
                    .padding(.vertical, 4)

                PopoverMenuActionRow(title: "退出 Sillicon", shortcut: "⌘Q", action: onQuit)
                    .keyboardShortcut("q", modifiers: .command)
            }
        }
        .padding(MenuBarPopoverMetrics.outerPadding)
        .frame(width: MenuBarPopoverMetrics.popoverWidth)
        .fixedSize(horizontal: false, vertical: true)
    }

    private var headerCard: some View {
        HStack(spacing: 10) {
            silliconIconBadge

            VStack(alignment: .leading, spacing: 1) {
                Text("共享此 Mac")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(.primary)
                Text(state.sharingSubtitle)
                    .font(.system(size: 11, weight: .regular))
                    .foregroundStyle(.secondary)
            }

            Spacer(minLength: 8)

            Toggle(
                "共享此 Mac",
                isOn: Binding(
                    get: { state.isSharingEnabled },
                    set: { onToggleSharing($0) }
                )
            )
            .toggleStyle(.switch)
            .controlSize(.small)
            .labelsHidden()
        }
        .padding(.horizontal, MenuBarPopoverMetrics.cardHorizontalPadding)
        .padding(.vertical, MenuBarPopoverMetrics.cardVerticalPadding)
        .background(moduleCardBackground)
    }

    private var silliconIconBadge: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .fill(
                    LinearGradient(
                        colors: [
                            Color(red: 0.11, green: 0.24, blue: 0.45),
                            Color(red: 0.06, green: 0.14, blue: 0.28),
                        ],
                        startPoint: .topLeading,
                        endPoint: .bottomTrailing
                    )
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 7, style: .continuous)
                        .strokeBorder(Color.white.opacity(0.16), lineWidth: 0.5)
                )

            Image(systemName: "macwindow.on.rectangle")
                .font(.system(size: 13, weight: .medium))
                .foregroundStyle(.white)
        }
        .frame(width: 28, height: 28)
        .opacity(state.isSharingEnabled ? 1.0 : 0.55)
    }

    private var pairingCodeCard: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("配对码")
                .font(.system(size: 11, weight: .regular))
                .foregroundStyle(.secondary)

            HStack(alignment: .center, spacing: 8) {
                Text(state.formattedPairingCode)
                    .font(.system(size: 26, weight: .semibold, design: .rounded))
                    .monospacedDigit()
                    .foregroundStyle(state.isSharingEnabled ? .primary : .tertiary)
                    .textSelection(.enabled)
                    .lineLimit(1)

                Spacer(minLength: 8)

                CopyCodeButton(
                    copied: state.copiedConfirmationVisible,
                    action: onCopyCode
                )
            }
        }
        .padding(.horizontal, MenuBarPopoverMetrics.cardHorizontalPadding)
        .padding(.vertical, MenuBarPopoverMetrics.cardVerticalPadding)
        .background(moduleCardBackground)
    }

    private var clientStatusCard: some View {
        HStack(spacing: 8) {
            Circle()
                .fill(statusDotColor)
                .frame(width: 7, height: 7)

            Text(state.clientStatusTitle)
                .font(.system(size: 12.5, weight: .medium))
                .foregroundStyle(state.isSharingEnabled ? .primary : .secondary)
                .lineLimit(1)

            Spacer(minLength: 8)

            if let detail = state.clientStatusDetail {
                Text(detail)
                    .font(.system(size: 11, weight: .regular))
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
            }
        }
        .padding(.horizontal, MenuBarPopoverMetrics.cardHorizontalPadding)
        .padding(.vertical, 9)
        .background(moduleCardBackground)
    }

    private var statusDotColor: Color {
        switch state.clientStatus {
        case .connected:
            return colorScheme == .dark
                ? Color(red: 0.196, green: 0.843, blue: 0.294)
                : Color(red: 0.157, green: 0.784, blue: 0.251)
        case .waiting:
            return colorScheme == .dark
                ? Color(red: 1.0, green: 0.624, blue: 0.039)
                : Color(red: 1.0, green: 0.584, blue: 0.0)
        case .stopped:
            return Color.secondary.opacity(0.45)
        }
    }

    private var moduleCardBackground: some View {
        RoundedRectangle(cornerRadius: MenuBarPopoverMetrics.cardCornerRadius, style: .continuous)
            .fill(
                colorScheme == .dark
                    ? Color.white.opacity(0.065)
                    : Color.white.opacity(0.62)
            )
            .overlay(
                RoundedRectangle(
                    cornerRadius: MenuBarPopoverMetrics.cardCornerRadius,
                    style: .continuous
                )
                .strokeBorder(
                    colorScheme == .dark
                        ? Color.white.opacity(0.10)
                        : Color.black.opacity(0.065),
                    lineWidth: 0.5
                )
            )
    }

    private var popoverDivider: some View {
        Rectangle()
            .fill(Color(nsColor: .separatorColor))
            .frame(height: 0.5)
            .padding(.horizontal, 2)
    }
}

private struct CopyCodeButton: View {
    let copied: Bool
    let action: () -> Void

    @Environment(\.colorScheme) private var colorScheme
    @State private var isHovered = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 4) {
                Image(systemName: copied ? "checkmark" : "doc.on.doc")
                    .font(.system(size: 10.5, weight: .semibold))
                    .foregroundStyle(copied ? checkmarkColor : .secondary)
                Text(copied ? "已拷贝" : "拷贝")
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(copied ? checkmarkColor : .primary)
            }
            .padding(.horizontal, 8)
            .frame(height: 24)
            .background(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .fill(buttonFill)
                    .overlay(
                        RoundedRectangle(cornerRadius: 6, style: .continuous)
                            .strokeBorder(buttonBorder, lineWidth: 0.5)
                    )
            )
        }
        .buttonStyle(.plain)
        .help("拷贝")
        .onHover { isHovered = $0 }
    }

    private var checkmarkColor: Color {
        colorScheme == .dark
            ? Color(red: 0.196, green: 0.843, blue: 0.294)
            : Color(red: 0.157, green: 0.784, blue: 0.251)
    }

    private var buttonFill: Color {
        if isHovered {
            return colorScheme == .dark ? Color.white.opacity(0.14) : Color.black.opacity(0.06)
        }
        return colorScheme == .dark ? Color.white.opacity(0.08) : Color.white.opacity(0.85)
    }

    private var buttonBorder: Color {
        colorScheme == .dark ? Color.white.opacity(0.14) : Color.black.opacity(0.10)
    }
}

private struct PopoverMenuActionRow: View {
    let title: String
    let shortcut: String?
    let action: () -> Void

    @State private var isHovered = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Text(title)
                    .font(.system(size: 13, weight: .regular))
                    .foregroundStyle(isHovered ? Color.white : Color.primary)
                Spacer(minLength: 8)
                if let shortcut {
                    Text(shortcut)
                        .font(.system(size: 12, weight: .regular))
                        .foregroundStyle(isHovered ? Color.white.opacity(0.85) : Color.secondary)
                }
            }
            .padding(.horizontal, 10)
            .frame(height: 26)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(
                    cornerRadius: MenuBarPopoverMetrics.menuRowCornerRadius,
                    style: .continuous
                )
                .fill(isHovered ? Color.accentColor : Color.clear)
            )
            .contentShape(
                RoundedRectangle(
                    cornerRadius: MenuBarPopoverMetrics.menuRowCornerRadius,
                    style: .continuous
                )
            )
        }
        .buttonStyle(.plain)
        .onHover { isHovered = $0 }
    }
}
