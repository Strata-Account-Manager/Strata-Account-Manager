<div align="center">

<img src="assets/branding/social-preview-1280x640.png" width="840" alt="Strata Account Manager Official Banner" />

# Strata Account Manager (`SAM`)

**Portable, Ultra-Lightweight Multi-Account &amp; Multi-Instance Manager**  
*Built from scratch in Rust, Tauri v2, and Svelte 5 for Windows, macOS, Linux, Android &amp; iOS.*

[![License: GPLv3](https://img.shields.io/badge/License-GPLv3-7FB2FF?style=for-the-badge)](LICENSE)
[![Rust](https://img.shields.io/badge/Core-Safe%20Rust-F74C00?style=for-the-badge&logo=rust&logoColor=white)](crates/sam-core)
[![Tauri v2](https://img.shields.io/badge/Shell-Tauri%20v2-24C8DB?style=for-the-badge&logo=tauri&logoColor=white)](src-tauri)
[![Svelte 5](https://img.shields.io/badge/UI-Svelte%205-FF3E00?style=for-the-badge&logo=svelte&logoColor=white)](ui)
[![Platforms](https://img.shields.io/badge/Platforms-Win%20%E2%80%A2%20macOS%20%E2%80%A2%20Linux%20%E2%80%A2%20Mobile-30D158?style=for-the-badge)](#-cross-platform-support)
[![Website](https://img.shields.io/badge/Website-GitHub%20Pages-C7B8FF?style=for-the-badge&logo=githubpages&logoColor=black)](https://strata-account-manager.github.io/Strata-Account-Manager/)
[![Discord](https://img.shields.io/badge/Discord-Join%20Community-5865F2?style=for-the-badge&logo=discord&logoColor=white)](https://discord.com/invite/nhgSPAjbrb)
[![Donate](https://img.shields.io/badge/Donate-Support%20SAM%20%E2%99%A5-EA4AAA?style=for-the-badge&logo=githubsponsors&logoColor=white)](#-support--donate)

[Download Latest Release](https://github.com/Strata-Account-Manager/Strata-Account-Manager/releases) • [Website](https://strata-account-manager.github.io/Strata-Account-Manager/) • [Discord](https://discord.com/invite/nhgSPAjbrb) • [26 Tools](#-26-account-tools-17-batch--9-single-safe) • [Getting Started](docs/guides/GETTING-STARTED.md) • [Donate ♥](#-support--donate)

</div>

---

## Why Strata Account Manager?

- **Portable Single Executable (~7.5 MB, ~23 MB RAM):** Click-and-run with native OS WebView (no embedded Chromium bloat, no Python installation). All persistent data lives strictly inside portable `SAMData/` next to the binary.
- **Encrypted Vault (`vault.samv`):** Argon2id (64 MiB) + AES-256-GCM authenticated encryption binding a 64-byte CRC32C header as AAD, native OS Keyring sealing (Windows DPAPI, macOS Keychain, Linux Secret Service), zeroized in-memory secrets (`zeroize`), atomic writes, and 6-hour rolling backups.
- **6-Format Export & Import With Native OS File Dialogs:** Export or import accounts via native Save As / Open File dialogs across **`.tsv`**, **`.docx`**, **`.json`**, **`.zip`**, **`.tar.gz`**, and **`.zstd`** — plus 1-click legacy `AccountData.json` migration.
- **Per-Account Proxy Engine 2.0 & Vietnam Login Guard:** Native HTTP, HTTPS, SOCKS4, and SOCKS5 routing via `ProxyRouter`, local loopback auth relay for isolated WebViews, 6 pool strategies, dedicated IP collision protection, and mandatory exit-IP advisories before every login.
- **6 Official Sign-In Flows Including Email OTP, Passkey & Real 2-Way Quick Login QR:** Username / Email / Phone + Password (auto RFC 6238 TOTP 2FA), passwordless Email One-Time Code, Passkey / Security Key, Cookie verification, official Roblox Quick Login QR PNG + 6-character code auto-polling and outbound device approval, isolated WebView or external Chromium with CRX2/CRX3/ZIP & Web Store link extension sync, and multi-format bulk paste.
- **Native Multi-Instance, Servers Explorer & Batch Inspector:** Pure-Rust Windows singleton handling, persisted Multi-Instance & Error 773 cookie lock states, atomic cross-platform FastFlags merging, window tiling grid, Public/VIP Server browser with TCP RTT region probing, 48×48 Player Finder, and multi-delimiter batch account lookup (username, user ID, account creation date, worn avatar, saved outfits).
- **Hardened Local API & Mobile Companion:** Opt-in `127.0.0.1` Bearer-authenticated HTTP API with CSRF & DNS-rebinding defenses, plus QR-paired `X25519 + ChaCha20-Poly1305` encrypted Mobile Companion remote control.

---

## Architecture Overview

```mermaid
flowchart TD
    UI["Svelte 5 Responsive UI (Desktop & Mobile)"] --> IPC["Tauri v2 Typed IPC Shell (src-tauri)"]
    IPC --> CORE["sam-core (#![forbid(unsafe_code)])"]
    CORE --> VAULT["Encrypted Vault (.samv) & 6-Format Transfer"]
    CORE --> PROXY["ProxyRouter + Loopback Auth Bridge + VietnamLoginGuard"]
    CORE --> PIPE["RobloxHttpPipeline (CSRF + Auto 2FA Replay)"]
    PIPE --> TOOLS["26 Modular Account Tools (17 Batch + 9 Single)"]
    IPC --> OS["Platform Adapters (Windows • macOS • Linux/Sober • Mobile)"]
```

```text
crates/
  sam-core/              # 100% Safe Rust (#![forbid(unsafe_code)]) domain, crypto, proxy, API, tools, transfer codecs
  sam-platform-windows/  # Native Win32 multi-instance, DPAPI, 773-Fix, log watcher, window grid, HKCU autostart
  sam-platform-macos/    # macOS open -n multi-instance, Keychain sealing, LaunchAgent autostart
  sam-platform-linux/    # Sober Flatpak (org.vinegarhq.Sober), Secret Service keyring, XDG autostart
  sam-platform-mobile/   # Android/iOS companion E2E client & isolated mobile deep-link bridge
src-tauri/               # Tauri v2 desktop/mobile shell, native Save/Open dialogs, isolated WebViews, CRX sync
ui/                      # Svelte 5 + TypeScript dark minimalist interface & responsive mobile dock
```

---

## 26 Account Tools (17 Batch + 9 Single-Safe)

| Mode | Count | Included Tools |
| :--- | :---: | :--- |
| **Batch + Single** | **17** | `Check Live Status`, `Check Robux Balance`, **`Change Display Name`** *(supports `[random_char:N]`, `[random_num:N]`, `[random_alnum:N]`, `[random_word]`, `[index]`, `[username]` + live preview)*, **`Change Password`** *(template variables + live 2FA & Security Key handoff)*, `Get Cookies`, `Copy Password` *(UserPass only + WARN popup)*, `Copy Credentials`, `Copy Full Credentials` *(user:pass:totp:cookie)*, `Copy Username`, `Formatted Text Export` *(5-OS Save Picker)*, **`Open Multi-Browser (2+)`**, `Read Email`, `Sign Out Other Sessions`, `Privacy & Social`, `Auto Equip Bundle`, `Inspect Avatar`, `List User Games` |
| **Single Only** *(auto-locked when >1 account selected)* | **9** | `Add or Change Email`, `Change Birthday`, `2FA & Passkey Manager`, `Create Gamepass`, `Publish Experience`, `Buy Gamepass`, `Buy Paid Experience`, `Outfit Viewer & Equip`, `Universe Sub-Places` |

---

## Cross-Platform Support

| Operating System | Client Launchers & Runtime | Keyring & Autostart | CI Release Artifact |
| :--- | :--- | :--- | :--- |
| **Windows 10 / 11 (x64)** | Official Player, Bloxstrap, Fishstrap, Native Multi-Instance, 773-Fix, Window Grid, FastFlags | Windows DPAPI + HKCU Run | `strata-account-manager-windows-x64.exe` |
| **macOS (ARM64 & Intel)** | Roblox.app (`open -n` Multi-Instance), Atomic FastFlags | macOS Keychain + LaunchAgent | `strata-account-manager-macos-{arm64,x64}.dmg` *(CI-built · testers wanted)* |
| **Linux (x64)** | Sober Flatpak (`org.vinegarhq.Sober`), XDG URI Handler, Atomic FastFlags | Secret Service + XDG `.desktop` | `strata-account-manager-linux-x64.AppImage` · `strata-account-manager-linux-x64.deb` |
| **Android & iOS** | Responsive mobile UI, `roblox://` deep links, X25519 + ChaCha20-Poly1305 Remote Control | Mobile Keystore / Keychain | `strata-account-manager-android-arm64.apk` · `strata-account-manager-ios-arm64-unsigned.ipa` |

> [!NOTE]
> **macOS Hardware Testing Notice & Open Tester Applications:**  
> The maintainer tests every supported platform **except macOS** directly (Windows, Linux, Android, and iOS), as physical Mac hardware is not currently available. macOS (`arm64` & `x64`) binaries are compiled and unit-tested on GitHub Actions `macos-latest`.  
> **Use a Mac and want to help?** Apply to join as a dedicated **macOS Beta Tester** by opening a [GitHub Issue](https://github.com/Strata-Account-Manager/Strata-Account-Manager/issues/new/choose) or messaging staff via `#open-ticket` on [Discord](https://discord.com/invite/nhgSPAjbrb)!
>
> **First-launch tip (macOS / Linux / iOS):**
> - **macOS (`.dmg`):** See [macOS Installation Guide](docs/guides/INSTALL-MACOS.md) (`xattr -dr com.apple.quarantine "/Applications/Strata Account Manager.app"`).
> - **Linux (`.AppImage` / `.deb` + Sober):** See [Linux Installation Guide](docs/guides/INSTALL-LINUX.md).
> - **iOS (`.ipa`):** Sideload `strata-account-manager-ios-arm64-unsigned.ipa` with **iLoader** (recommended) — see [iOS Installation Guide](docs/guides/INSTALL-IOS.md).

---

## Building From Source & Verifying Releases

```powershell
# Run all core, platform, and governance automated tests
cargo test --workspace

# Type-check and bundle the Svelte 5 frontend
pnpm --dir ui install --frozen-lockfile
pnpm --dir ui check
pnpm --dir ui build

# Run Tauri shell tests and build the portable release binary
cargo test --manifest-path src-tauri/Cargo.toml
cargo build --release --manifest-path src-tauri/Cargo.toml
```

Every official release is built reproducibly on GitHub Actions and published with **`SHA256SUMS.txt`** and **GitHub Build Provenance Attestations**:

```powershell
Get-FileHash .\strata-account-manager-windows-x64.exe -Algorithm SHA256
```

---

## Documentation

- [Getting Started](docs/guides/GETTING-STARTED.md)
- [Install on iOS (iLoader)](docs/guides/INSTALL-IOS.md)
- [Install on macOS (.dmg & Gatekeeper)](docs/guides/INSTALL-MACOS.md)
- [Install on Linux (.AppImage, .deb & Sober)](docs/guides/INSTALL-LINUX.md)
- [Migrating From Legacy Vaults](docs/guides/MIGRATING-FROM-RAM.md)
- [Local Loopback API & Mobile Companion](docs/guides/LOCAL-API-AND-MOBILE.md)
- [Security Policy](SECURITY.md)
- [Third-Party Licenses](THIRD-PARTY.md)
- [Trademark Notice](TRADEMARK.md)

---

## Support & Donate

**Strata Account Manager (`SAM`)** is 100% free and open-source under GNU GPLv3 with zero telemetry and zero hidden trackers. If SAM saves you time, you can support ongoing cross-platform maintenance via **VietQR** or **EVM Crypto**:

<div align="center">
<table>
  <tr>
    <th align="center" width="50%">VietQR (MB Bank — Napas 24/7)</th>
    <th align="center" width="50%">EVM Crypto (Multi-Chain USDT / USDC / ETH)</th>
  </tr>
  <tr>
    <td align="center" valign="top">
      <br />
      <img src="https://img.vietqr.io/image/MB-1114948631-compact2.png?addInfo=Support%20Strata%20Account%20Manager&accountName=NGUYEN%20NHAT%20NAM%20THIEN" alt="VietQR MB Bank" width="230" />
      <br /><br />
      <strong>Bank:</strong> MB Bank<br />
      <strong>Account:</strong> <code>1114948631</code><br />
      <strong>Name:</strong> <code>NGUYEN NHAT NAM THIEN</code><br />
      <strong>Memo:</strong> <code>Support Strata Account Manager</code>
      <br /><br />
    </td>
    <td align="center" valign="top">
      <br />
      <img src="docs/evm-qr.svg" alt="EVM Wallet QR Code" width="210" />
      <br /><br />
      <img src="https://img.shields.io/badge/Ethereum-3C3C3D?style=flat-square&logo=ethereum&logoColor=white" alt="Ethereum" />
      <img src="https://img.shields.io/badge/BNB%20Chain-F0B90B?style=flat-square&logo=binance&logoColor=black" alt="BNB Chain" />
      <img src="https://img.shields.io/badge/Polygon-8247E5?style=flat-square&logo=polygon&logoColor=white" alt="Polygon" />
      <img src="https://img.shields.io/badge/Base-0052FF?style=flat-square&logo=coinbase&logoColor=white" alt="Base" />
      <img src="https://img.shields.io/badge/Arbitrum-28A0F0?style=flat-square&logo=arbitrum&logoColor=white" alt="Arbitrum" />
      <br /><br />
      <strong>EVM Address:</strong><br />
      <code>0x053604912E01Af67bfeE921Fd4c3BBAe0c3A523b</code>
      <br /><br />
    </td>
  </tr>
</table>
</div>

---

## License & Disclaimer

Licensed under the **GNU General Public License v3.0** ([LICENSE](LICENSE)). Inspired by `ic3w0lf22/Roblox-Account-Manager` as an independent clean-room rewrite.

> **Disclaimer:** Strata Account Manager (`SAM`) is an independent open-source project and is not affiliated with, endorsed by, or sponsored by Roblox Corporation.
>
> **Third-Party Experience Names, Game Icons, Thumbnails & User Avatars:** `SAM` does not bundle, store in this repository, or redistribute any third-party experience names, game icons, thumbnails, or user avatar images. Any experience names and thumbnail/avatar images shown in the app are fetched directly client-side on the user's own device from public Roblox API/CDN endpoints into an ephemeral, auto-evicting local cache solely for personal account identification and quick experience access. All intellectual property rights in third-party experience names, icons, thumbnails, and avatars belong strictly to Roblox Corporation and the respective experience owners.
