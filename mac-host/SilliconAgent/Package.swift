// swift-tools-version: 6.0
// SilliconAgent — macOS Host Daemon for makedieorz/sillicon
// Compatible runtime deployment target: macOS 14.0 (Sonoma) through macOS 27 (Golden Gate)

import PackageDescription

let package = Package(
    name: "SilliconAgent",
    platforms: [
        .macOS(.v14)
    ],
    products: [
        .library(
            name: "SilliconAgentCore",
            targets: ["SilliconAgentCore"]
        ),
        .executable(
            name: "sillicon-agent",
            targets: ["SilliconAgent"]
        ),
    ],
    targets: [
        .target(
            name: "SilliconAgentCore",
            linkerSettings: [
                .linkedFramework("AppKit"),
                .linkedFramework("AudioToolbox"),
                .linkedFramework("CoreGraphics"),
                .linkedFramework("CoreMedia"),
                .linkedFramework("IOKit"),
                .linkedFramework("Metal"),
                .linkedFramework("ScreenCaptureKit"),
                .linkedFramework("VideoToolbox"),
            ]
        ),
        .executableTarget(
            name: "SilliconAgent",
            dependencies: ["SilliconAgentCore"]
        ),
        .testTarget(
            name: "SilliconAgentTests",
            dependencies: ["SilliconAgentCore"]
        ),
    ]
)
