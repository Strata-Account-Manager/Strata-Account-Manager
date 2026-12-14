# Security Policy — Strata Account Manager (`SAM`)

> **Document Version:** `1.0.2`
> **Changelog:**
> - `1.0.2` (2026-12-14) — Add official GitHub Security Advisories URL and verified maintainer email.
> - `1.0.1` (2026-12-13) — Refine build transparency section wording for public clarity.
> - `1.0.0` (2026-12-13) — Initial security invariants, zero-leak policy, and vulnerability disclosure guidelines.

## Core Security Invariants

1. **Local-First Encryption (`vault.samv`):** Account credentials and `.ROBLOSECURITY` cookies are encrypted locally with AES-256-GCM using keys derived via Argon2id (64 MiB) or wrapped by native OS keyrings (Windows DPAPI `CurrentUser`, macOS Keychain, Linux Secret Service, Android Keystore, iOS Keychain).
2. **Zero-Leak Memory & Logs:** Secrets are wrapped in zeroizing memory types and scrubbed by `SensitiveDataRedactor` before any log, diagnostic, or error output.
3. **Transparent Builds & Privacy:** `SAM` is distributed unobfuscated with no hidden telemetry or background tracking. Official releases are built transparently via CI with verifiable `SHA256SUMS.txt`.
4. **Loopback-Only Local API:** Optional local automation APIs are disabled by default, bind strictly to `127.0.0.1`, require constant-time Bearer token verification, and enforce `Host`/`Origin` validation against CSRF and DNS rebinding.
5. **Safe Proxy Routing:** Proxies are scoped per account/request without altering OS-wide proxy settings by default.

## Reporting a Vulnerability

If you discover a security vulnerability (credential leak, vault cryptography flaw, local API bypass, or supply-chain issue), please report it privately via [GitHub Security Advisories](https://github.com/Strata-Account-Manager/Strata-Account-Manager/security/advisories/new) or email `nguyennhatnamthien1@gmail.com` before public disclosure, including reproduction steps and affected versions.
