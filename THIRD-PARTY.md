# Third-Party Components & License Ledger

> **Document Version:** `1.0.11`
> **Changelog:**
> - `1.0.11` (2026-12-15) — Add explicit third-party runtime media attribution notice covering experience names, icons/thumbnails, and user avatar headshots.
> - `1.0.10` (2026-12-15) — Register direct `ring` dependency (Apache-2.0 AND ISC) for ECDSA P-256 Hardware-Backed Authentication keypairs and `x-bound-auth-token` signing.
> - `1.0.9` (2026-12-14) — Document `iroh` `tls-ring` TLS 1.3 feature configuration.
> - `1.0.8` (2026-12-14) — Register `iroh` (MIT OR Apache-2.0) for Tailscale-style P2P QUIC hole-punching and DERP relay multi-device sync.
> - `1.0.7` (2026-12-14) — Register `rfd` for native desktop Save As / Open File dialogs.
> - `1.0.6` (2026-12-14) — Register `flate2` for `.tar.gz` account archive export and import.
> - `1.0.5` (2026-12-13) — Register `zip` (deflate-only) for CRX2/CRX3/ZIP browser extension unpacking.
> - `1.0.4` (2026-12-13) — Register `axum`, `x25519-dalek`, `chacha20poly1305`, `ed25519-dalek`, and `windows-sys`.
> - `1.0.3` (2026-12-13) — Register `url`, `base64`, and `tokio-util` dependencies for proxy routing and challenge decoding.
> - `1.0.2` (2026-12-13) — Refine component descriptions to production-ready phrasing.
> - `1.0.1` (2026-12-13) — Register Rust cryptographic, vault, TOTP, configuration, async HTTP, and test dependencies.
> - `1.0.0` (2026-12-13) — Initial third-party license ledger.

All dependencies included in **Strata Account Manager (`SAM`)** are compatible with **GNU GPLv3** and documented below.

## Core Toolchain & Runtime Dependencies

| Component | Ecosystem | License | Purpose |
|---|---|---|---|
| `tauri` (v2) | Rust / Cargo | MIT OR Apache-2.0 | Cross-platform native OS WebView shell |
| `serde` / `serde_json` | Rust / Cargo | MIT OR Apache-2.0 | Typed serialization and configuration |
| `svelte` (v5) | npm / UI | MIT | Reactive zero-VDOM frontend framework |
| `vite` | npm / UI | MIT | Frontend bundler and dev server |
| `typescript` | npm / UI | Apache-2.0 | Static typing for frontend code |
| `Inter` Font | Typography | SIL Open Font License 1.1 | Minimalist UI typography |
| `thiserror` | Rust / Cargo | MIT OR Apache-2.0 | Structured typed error hierarchy (`SamError`) |
| `zeroize` | Rust / Cargo | Apache-2.0 OR MIT | Automatic memory scrubbing for `SecretString` and keys |
| `regex` | Rust / Cargo | MIT OR Apache-2.0 | `SensitiveDataRedactor` credential pattern scrubbing |
| `chrono` | Rust / Cargo | MIT OR Apache-2.0 | UTC timestamps for audit logs, backup rotation, and cookie aging |
| `uuid` | Rust / Cargo | Apache-2.0 OR MIT | Persistent account identifiers (`AccountRecord.account_id`) |
| `toml` | Rust / Cargo | MIT OR Apache-2.0 | Atomic TOML persistence for `ConfigRegistry` |
| `argon2` | Rust / Cargo | MIT OR Apache-2.0 | Argon2id KDF for `vault.samv` and Argon2i/id for legacy vault import |
| `aes-gcm` | Rust / Cargo | Apache-2.0 OR MIT | AES-256-GCM authenticated encryption with 64-byte header AAD |
| `crc32c` | Rust / Cargo | Apache-2.0 OR MIT | 64-byte `VaultHeaderV1` integrity checksum |
| `rand` | Rust / Cargo | MIT OR Apache-2.0 | OS CSPRNG for salts, nonces, tracker IDs, and one-time tokens |
| `zstd` | Rust / Cargo | MIT | Optional lossless payload compression (`VaultHeaderV1` flag bit 0) |
| `sha2` | Rust / Cargo | MIT OR Apache-2.0 | SHA-512 password pre-hash for legacy password-encrypted vault imports |
| `crypto_secretbox` | Rust / Cargo | MIT OR Apache-2.0 | Pure-Rust XSalsa20-Poly1305 authenticated decryption for legacy vault imports |
| `hmac` / `sha1` / `data-encoding` | Rust / Cargo | MIT OR Apache-2.0 | RFC 6238 TOTP code generation and Base32 decoding |
| `blake3` | Rust / Cargo | CC0-1.0 OR Apache-2.0 | Transport fingerprint hashing for `GeoIpCache` |
| `tokio` | Rust / Cargo | MIT | Async `RwLock` vault store, TCP relay, log broadcast channel, and async probing |
| `tokio-util` | Rust / Cargo | MIT | Cooperative `CancellationToken` lifecycle management |
| `url` | Rust / Cargo | MIT OR Apache-2.0 | RFC 3986 URI, IPv6 bracket normalization, and VIP server URL parsing |
| `base64` | Rust / Cargo | MIT OR Apache-2.0 | Base64 decoding and encoding for challenge metadata headers |
| `reqwest` | Rust / Cargo | MIT OR Apache-2.0 | Rustls + native SOCKS4/5 HTTP client with gzip support |
| `axum` | Rust / Cargo | MIT | Loopback-only local HTTP API server (`127.0.0.1`) |
| `x25519-dalek` | Rust / Cargo | BSD-3-Clause | Ephemeral X25519 key agreement for QR mobile companion pairing |
| `chacha20poly1305` | Rust / Cargo | MIT OR Apache-2.0 | End-to-end authenticated encryption for mobile companion commands |
| `ed25519-dalek` | Rust / Cargo | BSD-3-Clause | Ed25519 release signature verification for `SafeAutoUpdater` |
| `windows-sys` | Rust / Cargo | MIT OR Apache-2.0 | Native Windows Win32 API bindings for multi-instance, DPAPI, window grid, and WinInet |
| `zip` | Rust / Cargo | MIT | Deflate-only ZIP/CRX2/CRX3/DOCX archive creation and extraction |
| `flate2` | Rust / Cargo | MIT OR Apache-2.0 | GZIP compression and decompression for `.tar.gz` account archives |
| `rfd` | Rust / Cargo | MIT | Native OS Save As and Open File dialogs on Windows, macOS, and Linux |
| `iroh` | Rust / Cargo | MIT OR Apache-2.0 | P2P QUIC hole-punching (TLS 1.3 via `ring`), UPnP portmapping, and DERP relay fallback for cross-network sync |
| `ring` | Rust / Cargo | Apache-2.0 AND ISC | Native ECDSA P-256 (`secp256r1`) keypair generation and IEEE P1363 signing for Roblox Hardware-Backed Authentication (`x-bound-auth-token` & `secureAuthenticationIntent`) |
| `tempfile` *(dev)* | Rust / Cargo | MIT OR Apache-2.0 | Isolated temporary directories for automated unit tests |
| `wiremock` *(dev)* | Rust / Cargo | MIT OR Apache-2.0 | Local HTTP server mocking for Geo-IP and `VietnamLoginGuard` tests |

## Third-Party Runtime Media Notice (Not Bundled)

Strata Account Manager (`SAM`) does **not** bundle, store in source control, host, or redistribute any third-party experience names, game icons, thumbnails, or user avatar images. When enabled on the end user's device, those names and images are fetched live client-side from public Roblox endpoints into a temporary auto-evicting local cache exclusively for personal account identification and quick experience launching. All rights in such names and imagery belong exclusively to Roblox Corporation and the respective experience creators.
