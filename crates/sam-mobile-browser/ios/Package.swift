// swift-tools-version:5.3
// @version 1.0.0
// Changelog: 1.0.0 (2026-12-14) - Initial Swift Package manifest for SAM native iOS WKWebView cookie capture plugin.

import PackageDescription

let package = Package(
    name: "tauri-plugin-sam-mobile-browser",
    platforms: [
        .macOS(.v10_13),
        .iOS(.v15),
    ],
    products: [
        .library(
            name: "tauri-plugin-sam-mobile-browser",
            type: .static,
            targets: ["tauri-plugin-sam-mobile-browser"]
        )
    ],
    dependencies: [
        .package(name: "Tauri", path: "../.tauri/tauri-api")
    ],
    targets: [
        .target(
            name: "tauri-plugin-sam-mobile-browser",
            dependencies: [
                .byName(name: "Tauri")
            ],
            path: "Sources"
        )
    ]
)
