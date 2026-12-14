# Getting Started with Strata Account Manager (`SAM`)

> **Document Version:** `1.0.0`

## 1. Zero-Install Portable Launch

1. Download the release archive for your operating system from GitHub Releases and verify its checksum against `SHA256SUMS.txt`.
2. Extract `strata-account-manager.exe` into any writable folder and double-click to launch — no Python, Chromium, or external runtime installation is required.
3. On first launch, `SAM` automatically creates a portable `SAMData/` folder next to the executable containing `vault.samv`, `config.toml`, `logs/`, and isolated browser `profiles/`.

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
