# Nearby pairing loopback PoC

This is an isolated synthetic protocol experiment, not product code. It binds only to `127.0.0.1`, uses a one-day test TLS certificate and synthetic strings, keeps trust/pending state in memory, and never opens or writes a Vemi Vault. It does not start with Vemi Desktop.

It demonstrates the protocol primitives proposed in `docs/nearby-mvp-rfc.md`:

- HTTPS using a pinned self-signed server certificate (a browser cannot simply reuse this native trust model).
- Expiring one-time QR bootstrap secret and explicit approval/rejection.
- Device proof of possession with an Ed25519 key.
- Signed request challenge, replay rejection, transfer idempotency, unknown-device rejection and revocation.
- Refusal when the remote TLS certificate is not the pinned certificate.

It does **not** validate Windows firewall/DPAPI, Android Keystore, a real camera/QR scan, real Wi-Fi, mDNS, WebView/browser compatibility, mobile lifecycle, or production cryptography policy. OpenSSL 3 and Node.js 20+ are required. The script creates its certificate in a temporary directory and deletes it on exit.

Run manually from this directory:

```sh
node pairing-poc.mjs
```

Expected final line: `PASS: pinned TLS, explicit pairing, device proof, replay/idempotency, rejection, and revoke (loopback only)`.
