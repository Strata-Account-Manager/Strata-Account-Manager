// @version 1.0.0
// Changelog:
// - 1.0.0 (2026-12-16): Initial native iOS Roblox deep-link dispatcher using `UIApplication.shared.open` with automatic HTTPS Universal Link fallback.

import Tauri
import UIKit

internal struct LaunchDeepLinkArgs: Decodable {
    let uri: String
    let fallbackHttpsUri: String?
}

internal struct LaunchDeepLinkResult: Encodable {
    let launched: Bool
    let usedFallback: Bool
    let method: String
    let resolvedPackage: String?
    let errorDetail: String?
}

internal struct InstalledRobloxPackageItem: Encodable {
    let packageName: String
    let label: String
}

internal struct InstalledRobloxPackagesResult: Encodable {
    let packages: [InstalledRobloxPackageItem]
    let hasMultipleUserProfiles: Bool
    let userProfileCount: Int
}

internal enum RobloxDeepLinkBridge {
    static func listInstalledPackages(_ invoke: Invoke) {
        // iOS enforces single-instance app sandboxing natively.
        invoke.resolve(InstalledRobloxPackagesResult(
            packages: [],
            hasMultipleUserProfiles: false,
            userProfileCount: 1
        ))
    }

    static func launchDeepLink(_ invoke: Invoke) {
        do {
            let args = try invoke.parseArgs(LaunchDeepLinkArgs.self)
            let trimmed = args.uri.trimmingCharacters(in: .whitespacesAndNewlines)
            guard let primaryUrl = URL(string: trimmed), !trimmed.isEmpty else {
                invoke.reject("Invalid iOS Roblox deep-link URL")
                return
            }

            let fallbackUrl: URL? = args.fallbackHttpsUri
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .flatMap { $0.isEmpty ? nil : URL(string: $0) }

            DispatchQueue.main.async {
                UIApplication.shared.open(primaryUrl, options: [:]) { opened in
                    if opened {
                        invoke.resolve(LaunchDeepLinkResult(
                            launched: true,
                            usedFallback: false,
                            method: "ios_url_scheme",
                            resolvedPackage: nil,
                            errorDetail: nil
                        ))
                        return
                    }

                    guard let httpsUrl = fallbackUrl else {
                        invoke.resolve(LaunchDeepLinkResult(
                            launched: false,
                            usedFallback: false,
                            method: "failed",
                            resolvedPackage: nil,
                            errorDetail: "Roblox app is not installed or refused the roblox:// URL scheme."
                        ))
                        return
                    }

                    UIApplication.shared.open(httpsUrl, options: [:]) { fbOpened in
                        invoke.resolve(LaunchDeepLinkResult(
                            launched: fbOpened,
                            usedFallback: true,
                            method: fbOpened ? "ios_universal_link_fallback" : "failed",
                            resolvedPackage: nil,
                            errorDetail: fbOpened
                                ? "Roblox URL scheme unavailable; opened HTTPS Universal Link fallback."
                                : "Failed opening both roblox:// and HTTPS fallback URLs on iOS."
                        ))
                    }
                }
            }
        } catch {
            invoke.reject("Invalid iOS launchRobloxDeepLink arguments: \(error.localizedDescription)")
        }
    }
}
