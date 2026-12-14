# Migrating From Legacy Account Managers to `SAM`

> **Document Version:** `1.0.0`

## Supported Legacy Formats

`SAM` includes clean-room Rust importers that read existing account databases without requiring the legacy application to be installed:

1. **Legacy `AccountData.json` (v3.x):**
   - **Password-Encrypted:** Automatically detects the 64-byte header and decrypts using SHA-512 + Argon2 + XSalsa20-Poly1305.
   - **Windows DPAPI:** Automatically unprotects using native Windows `CryptUnprotectData` with the 56-byte shared legacy entropy.
   - **Plain JSON:** Parses UTF-8 JSON directly and preserves aliases, notes, numeric group sort prefixes (`007 Bank`), custom fields, `SavedPlaceId`, `SavedJobId`, `NoCookieRefresh`, and saved window rectangles.
2. **External JSON Bundles (`accounts.json` + `proxies.json`):**
   - Imports accounts, proxy profiles (HTTP/HTTPS/SOCKS4/SOCKS5), pools, and routing assignments into `SAM`.
3. **Themes (`RAMTheme.ini`):**
   - Open **Settings & Channels → Theme Studio** and paste your `RAMTheme.ini` contents to map legacy colors onto `SAM`'s CSS design tokens.

## Step-by-Step Migration

1. Unlock your `SAM` vault.
2. Open **Accounts Deck → + Add / Import**.
3. Paste the path to your existing `AccountData.json` (and password if encrypted) and click **Import Legacy Vault**.
4. Verify your migrated accounts appear in the deck; your original legacy file is never modified or deleted.
