// SPDX-License-Identifier: Apache-2.0 OR LicenseRef-Sillicon-Commercial
import AppKit
import Foundation

/// Lightweight macOS Menu Bar Host agent inspired by Sill's frictionless menu-bar experience.
@MainActor
public final class MenuBarHostRunner: NSObject, NSApplicationDelegate, NSMenuDelegate, NetServiceDelegate {
    private let tcpPort: UInt16
    private let pairingCode: String
    private let hostName: String
    private var statusItem: NSStatusItem?
    private var netService: NetService?
    private var daemonProcess: Process?
    private let windowCountItem = NSMenuItem(title: "", action: nil, keyEquivalent: "")

    public init(tcpPort: UInt16, pairingCode: String, hostName: String) {
        self.tcpPort = tcpPort
        self.pairingCode = pairingCode
        self.hostName = hostName
        super.init()
    }

    public func run(spawnDaemonIfStandalone: Bool) {
        let app = NSApplication.shared
        app.delegate = self
        app.setActivationPolicy(.accessory)

        if spawnDaemonIfStandalone {
            launchHostDaemonCompanionIfPresent()
        }

        let netService = NetService(
            domain: "local.",
            type: "_sillicon._tcp.",
            name: hostName,
            port: Int32(tcpPort)
        )
        netService.delegate = self
        netService.publish()
        self.netService = netService

        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        if let button = item.button {
            if let img = NSImage(
                systemSymbolName: "macwindow.on.rectangle",
                accessibilityDescription: "Sillicon Host"
            ) {
                img.isTemplate = true
                button.image = img
                button.imagePosition = .imageLeading
            }
            button.title = " Sillicon"
            button.toolTip = "Sillicon 远程窗口宿主 (\(pairingCode))"
        }

        let menu = NSMenu()
        menu.delegate = self

        let header = NSMenuItem(
            title: "Sillicon Mac 宿主 · \(hostName)",
            action: nil,
            keyEquivalent: ""
        )
        header.isEnabled = false
        menu.addItem(header)

        let codeItem = NSMenuItem(
            title: "配对码 Pairing Code: \(pairingCode)  (点击复制)",
            action: #selector(copyPairingCode),
            keyEquivalent: "c"
        )
        codeItem.target = self
        menu.addItem(codeItem)

        let portItem = NSMenuItem(
            title: "端口 TCP \(tcpPort) / QUIC \(tcpPort + 1) · 局域网广播已开启",
            action: nil,
            keyEquivalent: ""
        )
        portItem.isEnabled = false
        menu.addItem(portItem)

        windowCountItem.isEnabled = false
        refreshWindowCount()
        menu.addItem(windowCountItem)

        menu.addItem(.separator())

        let consoleItem = NSMenuItem(
            title: "打开 Sillicon 控制台...",
            action: #selector(openConsoleApp),
            keyEquivalent: "o"
        )
        consoleItem.target = self
        menu.addItem(consoleItem)

        let quitItem = NSMenuItem(
            title: "退出菜单栏宿主",
            action: #selector(quitHost),
            keyEquivalent: "q"
        )
        quitItem.target = self
        menu.addItem(quitItem)

        item.menu = menu
        self.statusItem = item
        app.run()
    }

    public func menuWillOpen(_ menu: NSMenu) {
        refreshWindowCount()
    }

    private func refreshWindowCount() {
        let count = StandardWindowEnumerator.enumerateOnScreenStandardWindows().count
        windowCountItem.title = "可共享标准窗口: \(count) 个"
    }

    @objc private func copyPairingCode() {
        let digits = pairingCode.filter(\.isASCII).filter { $0.isNumber }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(digits.isEmpty ? pairingCode : digits, forType: .string)
    }

    @objc private func openConsoleApp() {
        let appUrl = URL(fileURLWithPath: "/Applications/Sillicon.app")
        if FileManager.default.fileExists(atPath: appUrl.path) {
            NSWorkspace.shared.openApplication(
                at: appUrl,
                configuration: NSWorkspace.OpenConfiguration()
            )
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
        daemonProcess?.terminate()
        netService?.stop()
    }

    @objc private func quitHost() {
        daemonProcess?.terminate()
        netService?.stop()
        NSApplication.shared.terminate(nil)
    }

    private func launchHostDaemonCompanionIfPresent() {
        let execUrl = URL(fileURLWithPath: CommandLine.arguments[0])
        let candidates = [
            execUrl.deletingLastPathComponent().appendingPathComponent("sillicon").path,
            "/Applications/Sillicon.app/Contents/MacOS/sillicon",
        ]
        guard let bin = candidates.first(where: { FileManager.default.isExecutableFile(atPath: $0) }) else {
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
