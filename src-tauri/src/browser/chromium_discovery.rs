//! Cross-platform Chromium-family browser discovery, brand/version detection, and Chrome 137+ capability ranking.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-16): Compact OS path table and brand classification helpers to stay comfortably under 300 lines.
//! - 1.0.0 (2026-12-16): Initial ChromiumBrowserDiscovery with 3-OS browser scanning, zero-spawn version inspection, and Chrome 137+ classification.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Chromium-family browser brand classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChromiumBrand {
    /// Official Chrome for Testing automation build.
    ChromeForTesting,
    /// Unbranded Chromium or Ungoogled-Chromium build.
    Chromium,
    /// Brave Browser.
    Brave,
    /// Microsoft Edge.
    Edge,
    /// Official Google-branded Chrome (removed `--load-extension` in v137+).
    GoogleChrome,
    /// User-selected custom Chromium executable path.
    Custom,
}

/// Extension loading capability classification for a discovered Chromium binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionLoadSupport {
    /// Accepts `--disable-extensions-except` and `--load-extension` command-line flags natively.
    CliFlagsSupported,
    /// Branded Google Chrome 137+ (uses runtime CDP fallback + warning if blocked).
    Chrome137CdpFallback,
    /// Custom user-chosen binary whose channel could not be verified automatically.
    CustomUnverified,
}

/// Rich metadata for one installed Chromium-family browser discovered on the host OS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedChromiumBrowser {
    /// Absolute path to the browser executable.
    pub path: String,
    /// Friendly display name shown in the UI selector.
    pub display_name: String,
    /// Detected browser brand.
    pub brand: ChromiumBrand,
    /// Detected version string when inspectable from the application bundle/folder.
    pub version: Option<String>,
    /// Parsed Chromium major version number when available.
    pub major_version: Option<u32>,
    /// Extension loading capability mode.
    pub load_support: ExtensionLoadSupport,
    /// Human-readable compatibility note shown in UI tooltips/badges.
    pub support_note: String,
    /// Priority rank when extensions are active (lower value = preferred first).
    pub priority_rank: u8,
    /// True if this entry came from the user's persisted custom executable setting.
    pub is_custom: bool,
}

/// Discovers, inspects, and ranks Chromium-family browsers on Windows, macOS, and Linux.
pub struct ChromiumBrowserDiscovery;

impl ChromiumBrowserDiscovery {
    /// Discovers all installed Chromium-family browsers plus optional `custom_exe_path`, ranked by compatibility.
    pub fn discover_all(custom_exe_path: Option<&str>) -> Vec<DetectedChromiumBrowser> {
        let mut raw_candidates: Vec<(ChromiumBrand, PathBuf, bool)> = Vec::new();
        if let Some(custom) = custom_exe_path.map(str::trim).filter(|s| !s.is_empty()) {
            let pb = PathBuf::from(custom);
            if pb.is_file() {
                raw_candidates.push((infer_brand_from_path(&pb), pb, true));
            }
        }
        collect_os_browser_candidates(&mut raw_candidates);

        let mut seen = BTreeSet::new();
        let mut discovered = Vec::new();
        for (brand, path, is_custom) in raw_candidates {
            if !path.is_file() || !seen.insert(path.to_string_lossy().to_ascii_lowercase()) {
                continue;
            }
            discovered.push(build_browser_descriptor(brand, &path, is_custom));
        }
        discovered.sort_by_key(|b| (u8::from(!b.is_custom), b.priority_rank, b.display_name.clone()));
        discovered
    }

    /// Classifies an arbitrary user-supplied executable path cleanly.
    pub fn inspect_path(path: &Path, is_custom: bool) -> DetectedChromiumBrowser {
        build_browser_descriptor(infer_brand_from_path(path), path, is_custom)
    }

    /// Selects the optimal browser, preferring `--load-extension`-compatible builds when `has_extensions`.
    pub fn select_best(
        discovered: &[DetectedChromiumBrowser],
        explicit_exe: Option<&str>,
        has_extensions: bool,
    ) -> Option<DetectedChromiumBrowser> {
        if let Some(explicit) = explicit_exe.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(found) = discovered.iter().find(|b| b.path.eq_ignore_ascii_case(explicit)) {
                return Some(found.clone());
            }
            let pb = PathBuf::from(explicit);
            if pb.is_file() {
                return Some(Self::inspect_path(&pb, true));
            }
        }
        if has_extensions
            && let Some(compat) = discovered.iter().find(|b| b.load_support == ExtensionLoadSupport::CliFlagsSupported)
        {
            return Some(compat.clone());
        }
        discovered.first().cloned()
    }
}

fn build_browser_descriptor(brand: ChromiumBrand, path: &Path, is_custom: bool) -> DetectedChromiumBrowser {
    let version = detect_browser_version(path);
    let major_version = version.as_deref().and_then(|v| v.split('.').next()).and_then(|m| m.parse::<u32>().ok());
    let (base_name, load_support, priority_rank, support_note) = match brand {
        ChromiumBrand::ChromeForTesting => ("Chrome for Testing", ExtensionLoadSupport::CliFlagsSupported, 10, "Full --load-extension support (automation build)"),
        ChromiumBrand::Chromium => ("Chromium / Ungoogled", ExtensionLoadSupport::CliFlagsSupported, 15, "Full --load-extension CLI support (unbranded build)"),
        ChromiumBrand::Brave => ("Brave Browser", ExtensionLoadSupport::CliFlagsSupported, 20, "Supports --load-extension CLI flags"),
        ChromiumBrand::Edge => ("Microsoft Edge", ExtensionLoadSupport::CliFlagsSupported, 25, "Supports --load-extension CLI flags (pre-installed on Windows)"),
        ChromiumBrand::GoogleChrome if major_version.is_none_or(|m| m >= 137) => (
            "Google Chrome",
            ExtensionLoadSupport::Chrome137CdpFallback,
            80,
            "Chrome 137+ removed --load-extension; SAM uses CDP fallback & warns if blocked",
        ),
        ChromiumBrand::GoogleChrome => ("Google Chrome", ExtensionLoadSupport::CliFlagsSupported, 30, "Legacy Chrome (<137) supports --load-extension CLI flags"),
        ChromiumBrand::Custom => ("Custom Chromium Browser", ExtensionLoadSupport::CustomUnverified, 12, "User-configured browser binary (attempts CLI extension flags)"),
    };
    let display_name = match (&version, is_custom) {
        (Some(ver), true) => format!("{base_name} v{ver} [Custom]"),
        (Some(ver), false) => format!("{base_name} v{ver}"),
        (None, true) => format!("{base_name} [Custom]"),
        (None, false) => base_name.to_owned(),
    };
    DetectedChromiumBrowser {
        path: path.display().to_string(),
        display_name,
        brand,
        version,
        major_version,
        load_support,
        support_note: support_note.to_owned(),
        priority_rank,
        is_custom,
    }
}

fn infer_brand_from_path(path: &Path) -> ChromiumBrand {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    if lower.contains("chrome-for-testing") || lower.contains("chrome for testing") || lower.contains("chrome-win64") {
        ChromiumBrand::ChromeForTesting
    } else if lower.contains("ungoogled") || lower.contains("chromium") {
        ChromiumBrand::Chromium
    } else if lower.contains("brave") {
        ChromiumBrand::Brave
    } else if lower.contains("msedge") || lower.contains("microsoft edge") || lower.contains("microsoft-edge") {
        ChromiumBrand::Edge
    } else if lower.contains("google\\chrome") || lower.contains("google/chrome") || lower.contains("google chrome") || lower.contains("google-chrome")
        || path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case("chrome.exe"))
    {
        ChromiumBrand::GoogleChrome
    } else {
        ChromiumBrand::Custom
    }
}

fn detect_browser_version(path: &Path) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        let mut versions: Vec<String> = std::fs::read_dir(path.parent()?)
            .ok()?
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| {
                let parts: Vec<&str> = n.split('.').collect();
                parts.len() >= 3 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
            })
            .collect();
        versions.sort();
        versions.pop()
    }
    #[cfg(target_os = "macos")]
    {
        let raw = std::fs::read_to_string(path.parent()?.parent()?.join("Info.plist")).ok()?;
        let after = &raw[raw.find("CFBundleShortVersionString")?..];
        let rest = &after[after.find("<string>")? + 8..];
        let ver = rest[..rest.find("</string>")?].trim();
        (!ver.is_empty()).then(|| ver.to_owned())
    }
    #[cfg(target_os = "linux")]
    {
        let out = std::process::Command::new(path).arg("--version").output().ok()?;
        String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .find(|t| t.chars().next().is_some_and(|c| c.is_ascii_digit()) && t.contains('.'))
            .map(ToOwned::to_owned)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = path;
        None
    }
}

fn collect_os_browser_candidates(out: &mut Vec<(ChromiumBrand, PathBuf, bool)>) {
    #[cfg(target_os = "windows")]
    for root_var in ["LOCALAPPDATA", "PROGRAMFILES", "PROGRAMFILES(X86)"] {
        let Some(root) = std::env::var_os(root_var) else { continue };
        let base = PathBuf::from(root);
        for (brand, rel) in [
            (ChromiumBrand::ChromeForTesting, "chrome-for-testing\\chrome.exe"),
            (ChromiumBrand::ChromeForTesting, "Chromium\\chrome-win64\\chrome.exe"),
            (ChromiumBrand::Chromium, "Chromium\\Application\\chrome.exe"),
            (ChromiumBrand::Chromium, "Ungoogled Chromium\\chrome.exe"),
            (ChromiumBrand::Brave, "BraveSoftware\\Brave-Browser\\Application\\brave.exe"),
            (ChromiumBrand::Edge, "Microsoft\\Edge\\Application\\msedge.exe"),
            (ChromiumBrand::GoogleChrome, "Google\\Chrome\\Application\\chrome.exe"),
        ] {
            out.push((brand, base.join(rel), false));
        }
    }
    #[cfg(target_os = "macos")]
    for (brand, abs) in [
        (ChromiumBrand::ChromeForTesting, "/Applications/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing"),
        (ChromiumBrand::Chromium, "/Applications/Chromium.app/Contents/MacOS/Chromium"),
        (ChromiumBrand::Brave, "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser"),
        (ChromiumBrand::Edge, "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"),
        (ChromiumBrand::GoogleChrome, "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"),
    ] {
        out.push((brand, PathBuf::from(abs), false));
    }
    #[cfg(target_os = "linux")]
    for (brand, bin) in [
        (ChromiumBrand::ChromeForTesting, "/usr/bin/chrome-for-testing"),
        (ChromiumBrand::Chromium, "/usr/bin/ungoogled-chromium"),
        (ChromiumBrand::Chromium, "/usr/bin/chromium"),
        (ChromiumBrand::Chromium, "/usr/bin/chromium-browser"),
        (ChromiumBrand::Brave, "/usr/bin/brave-browser"),
        (ChromiumBrand::Edge, "/usr/bin/microsoft-edge"),
        (ChromiumBrand::GoogleChrome, "/usr/bin/google-chrome"),
        (ChromiumBrand::GoogleChrome, "/usr/bin/google-chrome-stable"),
    ] {
        out.push((brand, PathBuf::from(bin), false));
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_cli_compatible_browsers_ahead_of_chrome_137_when_extensions_present() {
        let chrome138 = DetectedChromiumBrowser {
            path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".to_owned(),
            display_name: "Google Chrome v138.0.0.0".to_owned(),
            brand: ChromiumBrand::GoogleChrome,
            version: Some("138.0.0.0".to_owned()),
            major_version: Some(138),
            load_support: ExtensionLoadSupport::Chrome137CdpFallback,
            support_note: String::new(),
            priority_rank: 80,
            is_custom: false,
        };
        let edge = DetectedChromiumBrowser {
            path: "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe".to_owned(),
            display_name: "Microsoft Edge v137.0.0.0".to_owned(),
            brand: ChromiumBrand::Edge,
            version: Some("137.0.0.0".to_owned()),
            major_version: Some(137),
            load_support: ExtensionLoadSupport::CliFlagsSupported,
            support_note: String::new(),
            priority_rank: 25,
            is_custom: false,
        };
        let picked = ChromiumBrowserDiscovery::select_best(&[chrome138, edge], None, true);
        assert_eq!(picked.map(|b| b.brand), Some(ChromiumBrand::Edge));
    }
}
