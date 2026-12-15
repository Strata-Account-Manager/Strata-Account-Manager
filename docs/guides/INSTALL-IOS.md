# Installing Strata Account Manager (`SAM`) on iOS

> **Document Version:** `1.0.0`  
> **Changelog:**  
> - `1.0.0` (2026-12-15) — Initial iOS installation guide recommending `iLoader` for fast `.ipa` sideloading.

Strata Account Manager (`SAM`) distributes an unsigned ARM64 `.ipa` package (`strata-account-manager-ios-arm64-unsigned.ipa`) on [GitHub Releases](https://github.com/Strata-Account-Manager/Strata-Account-Manager/releases) so iOS users can sideload directly without jailbreaking.

---

## Recommended Method: Sideload With iLoader (Fastest)

**iLoader** is the fastest and cleanest way to sign and install `SAM` onto your iPhone or iPad (iOS 15.0+).

### Prerequisites
- An iPhone or iPad running **iOS 15.0 or later**
- **iLoader** installed on your Windows, macOS, or Linux computer (or your preferred iOS sideloading tool)
- A USB cable (or Wi-Fi pairing enabled in iLoader) and an Apple ID for signing
- The latest `strata-account-manager-ios-arm64-unsigned.ipa` downloaded from [GitHub Releases](https://github.com/Strata-Account-Manager/Strata-Account-Manager/releases)

### Step-by-Step Installation
1. **Download the `.ipa`:** Open the latest `SAM` release on GitHub and download `strata-account-manager-ios-arm64-unsigned.ipa`. *(Optional: verify its SHA-256 checksum against `SHA256SUMS.txt`.)*
2. **Connect Your Device:** Connect your iPhone/iPad to your computer and unlock the screen (tap **Trust This Computer** if prompted).
3. **Sideload via iLoader:**
   - Open **iLoader** and select your connected device.
   - Choose **Install IPA** (or drag and drop `strata-account-manager-ios-arm64-unsigned.ipa` into iLoader).
   - Sign in with your Apple ID when prompted to sign the bundle for your device, then wait for installation to complete.
4. **Trust the Developer Certificate (First Time Only):**
   - On your iPhone/iPad, open **Settings → General → VPN & Device Management**.
   - Select your Apple ID under **Developer App** and tap **Trust**.
5. **Enable Developer Mode (iOS 16+):**
   - If iOS asks for Developer Mode, open **Settings → Privacy & Security → Developer Mode**, toggle it **ON**, and restart your device when prompted.
6. **Launch `SAM`:** Tap the **SAM** icon on your Home Screen.

---

## First-Launch Permissions & Tips
- **Local Network Permission:** Allow **Local Network** access when prompted so `SAM` can pair with your PC or another mobile device over Wi-Fi for end-to-end encrypted vault sync.
- **Game Deep Links (`roblox://`):** `SAM` launches experiences directly into the official iOS Roblox app via `roblox://experiences/start` (with automatic Universal Link fallback). Tap **Open** when iOS asks to confirm switching to the Roblox app.
- **Updates:** When a newer release is available, `SAM` displays a one-time update prompt with a direct link to GitHub Releases. Download the new `.ipa` and install it over the existing app in **iLoader** — your encrypted vault stored inside the app sandbox is preserved as long as you sign with the same Apple ID / bundle identifier.
- **Alternative Sideloaders:** Users who already rely on **TrollStore**, **SideStore**, or **Sideloadly** can install the exact same `strata-account-manager-ios-arm64-unsigned.ipa` file.
