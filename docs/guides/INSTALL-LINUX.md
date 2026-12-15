# Installing Strata Account Manager (`SAM`) on Linux

> **Document Version:** `1.0.0`  
> **Changelog:**  
> - `1.0.0` (2026-12-15) — Initial Linux installation guide covering `.AppImage`, `.deb`, and Sober Flatpak integration.

Strata Account Manager (`SAM`) ships two native Linux `x86_64` packages on [GitHub Releases](https://github.com/Strata-Account-Manager/Strata-Account-Manager/releases):
- **Universal Portable `.AppImage`:** `strata-account-manager-linux-x64.AppImage` *(works across Arch, Fedora, Ubuntu, Mint, Debian, openSUSE, SteamOS)*
- **Debian / Ubuntu `.deb`:** `strata-account-manager-linux-x64.deb`

*(Optional: verify checksums with `sha256sum strata-account-manager-linux-x64.*` against `SHA256SUMS.txt`.)*

---

## Option 1 — Universal `.AppImage` (Portable)
1. Download `strata-account-manager-linux-x64.AppImage` from [GitHub Releases](https://github.com/Strata-Account-Manager/Strata-Account-Manager/releases).
2. Mark the file executable and launch it:

```bash
chmod +x ./strata-account-manager-linux-x64.AppImage
./strata-account-manager-linux-x64.AppImage
```

> **Note:** On Ubuntu 22.04 / 24.04+, if AppImage reports a missing FUSE library, install `libfuse2t64` (or `libfuse2`), or run with `--appimage-extract-and-run`.

---

## Option 2 — Debian / Ubuntu `.deb` Package
Install cleanly with `apt` so system WebKitGTK dependencies (`libwebkit2gtk-4.1-0`, `libgtk-3-0`) are resolved automatically:

```bash
sudo apt update
sudo apt install ./strata-account-manager-linux-x64.deb
```

Launch **Strata Account Manager** from your desktop application menu or by running `strata-account-manager` in a terminal.

---

## Connecting Sober (Flatpak) for Game Launching
On Linux, `SAM` launches games through **Sober** (`org.vinegarhq.Sober`) via native `roblox://` deep links, with automatic fallback to your system `xdg-open` URI handler.

1. Install Flatpak (if not already installed) and add Flathub:
   ```bash
   flatpak remote-add --if-not-exists flathub https://flathub.org/repo/flathub.flatpakrepo
   ```
2. Install **Sober** from VinegarHQ / Flathub:
   ```bash
   flatpak install flathub org.vinegarhq.Sober
   ```
3. Run Sober once to complete initial setup, then launch experiences directly from `SAM`'s **Vault Quick Launch** or **Quick Join** tab.

---

## Linux Notes
- **Keyring Sealing:** `SAM` integrates with the Freedesktop **Secret Service** API (GNOME Keyring / KWallet) when using OS Keyring vault unlock.
- **Data Directory:** When running from an installed `.deb` or mounted `.AppImage`, `SAM` stores persistent data in `$XDG_DATA_HOME/io.github.strataaccountmanager` (typically `~/.local/share/io.github.strataaccountmanager/`).
- **Updating `SAM`:** Replace the `.AppImage` file or install the newer `.deb` via `sudo apt install ./strata-account-manager-linux-x64.deb`. Your encrypted vault is preserved across upgrades.
