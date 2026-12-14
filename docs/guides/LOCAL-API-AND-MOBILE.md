# Local Loopback API & Mobile Companion Control

> **Document Version:** `1.0.0`

## 1. Local Loopback HTTP API (`127.0.0.1`)

The local HTTP API is **disabled by default**. When enabled in **Remote & Mobile**:

- Binds strictly to `127.0.0.1:<port>` (never `0.0.0.0`).
- Rejects startup if the Bearer token is empty.
- Verifies `Authorization: Bearer <token>` in constant time on every protected route.
- Rejects non-loopback `Host` headers (DNS Rebinding defense) and cross-origin browser `Origin` headers (CSRF defense).
- Enforces granular opt-in permissions (`AllowGetAccounts`, `AllowLaunch`, `AllowEdit`, `AllowGetCookie`).

### Example Authorized Request
```powershell
Invoke-RestMethod -Uri "http://127.0.0.1:7963/v1/accounts" `
  -Headers @{ Authorization = "Bearer <YOUR_TOKEN>" }
```

## 2. Mobile Companion End-to-End Encrypted Pairing

Control your desktop account fleet safely from Android or iOS over LAN or a private VPN (such as Tailscale) with zero relay servers:

1. Open **Remote & Mobile → Generate One-Time QR Offer** on desktop `SAM`.
2. Scan the QR payload (containing an ephemeral `X25519` public key and single-use 6-digit PIN) in the mobile companion.
3. Both endpoints derive a unique 32-byte session key (`X25519 + BLAKE3`) and encrypt every command/response frame using `ChaCha20-Poly1305` with strictly monotonic anti-replay sequence numbers bound into AEAD AAD.
4. Revoke any paired mobile device instantly from the **Remote & Mobile** hub.
