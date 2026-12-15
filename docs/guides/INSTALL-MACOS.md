# Installing Strata Account Manager (`SAM`) on macOS

> **Document Version:** `1.0.0`  
> **Changelog:**  
> - `1.0.0` (2026-12-15) — Initial macOS `.dmg` installation and Gatekeeper guide for Apple Silicon and Intel Macs.

Strata Account Manager (`SAM`) provides native macOS `.dmg` disk images built on GitHub Actions for both **Apple Silicon (`arm64`)** and **Intel (`x64`)** Macs running **macOS 11.0 (Big Sur) or later**.

---

## Choosing the Right Package
From [GitHub Releases](https://github.com/Strata-Account-Manager/Strata-Account-Manager/releases):
- **Apple Silicon (M1 / M2 / M3 / M4):** `strata-account-manager-macos-arm64.dmg`
- **Intel Mac (`x86_64`):** `strata-account-manager-macos-x64.dmg`

*(Optional: verify the downloaded `.dmg` with `shasum -a 256 strata-account-manager-macos-*.dmg` against `SHA256SUMS.txt`.)*

---

## Step-by-Step Installation
1. Double-click the downloaded `.dmg` file to mount the disk image.
2. Drag **Strata Account Manager.app** into the **Applications** folder shortcut inside the `.dmg` window.
3. Eject the mounted `.dmg` volume from Finder.

---

## Opening an Unsigned Open-Source Build (macOS Gatekeeper)
Because `SAM` is a community-funded GNU GPLv3 open-source project and is not notarized with a paid Apple Developer ID certificate, macOS Gatekeeper may display *"Strata Account Manager cannot be opened because the developer cannot be verified"* or *"App is damaged"* on first launch.

### Option A — Remove the Quarantine Attribute via Terminal (Recommended)
Run the following command once in **Terminal**:

```bash
xattr -dr com.apple.quarantine "/Applications/Strata Account Manager.app"
```

Then open **Strata Account Manager** normally from **Applications** or Spotlight.

### Option B — Allow via System Settings
1. Try opening **Strata Account Manager.app** once (or Control-click → **Open**).
2. Open **System Settings → Privacy & Security**.
3. Scroll down to the **Security** section and click **Open Anyway** next to the `Strata Account Manager` notice.

---

## macOS Notes
- **Vault Location & Keychain:** `SAM` stores its encrypted vault (`vault.samv`) inside your standard macOS Application Support directory (`~/Library/Application Support/io.github.strataaccountmanager/`) and seals keys using the native **macOS Keychain**.
- **Launching Games & Multi-Instance:** `SAM` integrates with macOS Launch Services (`open -a /Applications/Roblox.app` and `open -n` when Multi-Instance is enabled in Settings).
- **Updating `SAM`:** Download the newer `.dmg` from GitHub Releases, drag **Strata Account Manager.app** into **Applications** (choose **Replace**), and re-run the `xattr` command above if prompted. Your vault data in Application Support remains untouched.
