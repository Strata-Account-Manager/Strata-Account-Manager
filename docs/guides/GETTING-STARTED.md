# Getting Started with Strata Account Manager (`SAM`)

> **Document Version:** `1.0.2`
> **Changelog:**
> - `1.0.2` (2026-12-16) — Link official Discord community invite, align release package filenames (`.dmg`, `.AppImage`/`.deb`), and link platform installation guides including iLoader for iOS.
> - `1.0.1` (2026-12-14) — Add per-OS first-launch instructions (macOS Gatekeeper, Linux, Android APK, iOS unsigned IPA) and macOS dedicated tester recruitment notice.
> - `1.0.0` (2026-12-13) — Initial Getting Started guide.

## 1. Zero-Install Portable Launch

1. Download the release archive for your operating system from GitHub Releases and verify its checksum against `SHA256SUMS.txt`.
2. Extract `strata-account-manager.exe` into any writable folder and double-click to launch — no Python, Chromium, or external runtime installation is required.
3. On first launch, `SAM` automatically creates a portable `SAMData/` folder next to the executable containing `vault.samv`, `config.toml`, `logs/`, and isolated browser `profiles/`.

### Platform First-Launch Notes

- **Windows (x64):** Double-click `strata-account-manager-windows-x64.exe` directly — no installer needed.
- **Linux (x64):** Run `strata-account-manager-linux-x64.AppImage` (`chmod +x`) or install `strata-account-manager-linux-x64.deb` — see [Linux Installation Guide](INSTALL-LINUX.md).
- **macOS (Apple Silicon `arm64` & Intel `x64`):** Open `strata-account-manager-macos-{arm64,x64}.dmg`, drag **Strata Account Manager** to Applications, and clear Gatekeeper quarantine once (`xattr -dr com.apple.quarantine "/Applications/Strata Account Manager.app"`) — see [macOS Installation Guide](INSTALL-MACOS.md).
- **Android (ARM64):** Install `strata-account-manager-android-arm64.apk` directly on Android 8.0+ (API 26+).
- **iOS (ARM64 Unsigned IPA):** Sideload `strata-account-manager-ios-arm64-unsigned.ipa` quickly with **iLoader** (recommended) — see [iOS Installation Guide](INSTALL-IOS.md).

> **macOS Testing Notice — Dedicated macOS Testers Wanted:**  
> The project maintainer actively tests **Windows, Linux, Android, and iOS**, but does **not** own physical macOS hardware. All macOS (`arm64` & `x64`) binaries are compiled and unit-tested automatically on GitHub Actions (`macos-latest`). If you use a Mac and would like to help verify real-world macOS releases, you are welcome to apply as a dedicated **macOS Beta Tester** via [GitHub Issues](https://github.com/Strata-Account-Manager/Strata-Account-Manager/issues/new/choose) or [our official Discord server](https://discord.com/invite/nhgSPAjbrb)!

## 2. Unlocking Your Vault

- **Master Password Mode (Recommended):** Enter a strong master password to encrypt `vault.samv` with Argon2id (64 MiB) + AES-256-GCM.
- **OS Key Mode:** Leave the password blank to seal your local vault key using host-bound protection.

## 3. Adding Accounts & Understanding Login Methods

Open **Accounts Deck → Add / Import** to paste multi-line inputs in any supported format:
- `username:password`
- `username:password:totp_secret_or_6digit`
- Raw `.ROBLOSECURITY` cookie or `username:cookie`

> **Important Note on Password-Only Tools:** Tools such as **Copy Password**, **Copy Credentials**, and **Change Password** only operate on accounts signed in via **Username & Password** with a saved password. Running them on Cookie, Quick Login, or Browser-imported accounts logs an English `WARN` audit entry and opens a warning popup explaining why the operation was skipped.

## 4. Vietnam Region Login Guard

Whenever your active connection (Direct or assigned Proxy) exits in Vietnam (`VN`), `SAM` pauses sign-in flows and displays the **Vietnam Network Region Detected** modal. From there you can:
1. Click **Configure / Assign Proxy** to route the account through a non-Vietnam HTTP/SOCKS5 proxy.
2. Enable an external VPN and click **Re-check Connection**.
3. Click **Continue Anyway (Once)** to proceed strictly for that single sign-in attempt.
