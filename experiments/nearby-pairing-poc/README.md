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

## Synthetic filesystem crash model

Run with Python 3.11+ (standard library only):

```sh
python3 -B receipt_crash_simulation.py -v
```

The model creates only new temporary synthetic datasets. It uses a distinct `---synthetic-json` format, a canonical journal/head, predetermined IDs, SQLite as a disposable projection and child-process `os._exit` fault injection. No Vemi Rust code or real Vault is imported. It does not run automatically in the application or in current CI.

Tests cover pre/post-publication process crashes, uncertain write outcomes, lost SQLite, concurrent processes, digest conflict/JSON field order, late analysis failure, edits/soft delete, corrupt/truncated journal, PREPARED source ambiguity and old/current snapshot restore. A reference provenance-only example demonstrates evidence loss when origin is cleanly removed. An explicit counterexample test demonstrates duplicate creation when **all** journal/head evidence is erased consistently; preserving canonical history is a necessary assumption, not a universal guarantee.

Missing PREPARED source returns `recovery_required`, retaining its original ID. This intentionally sacrifices automatic progress rather than recreating possibly deleted data. The model validates the B algorithm in [reliability](../../docs/nearby-reliability.md) and [ADR](../../docs/adr/nearby-001-durable-transfer-journal.md). It is not a production journal format, Windows test, disk-full simulation, hardware power-loss test, mobile persistence test or real Rust capture/backup integration test.
