# Sync security and privacy — accepted design

The executable simulator models authenticated identities as tuples, not tokens or real
cryptography. No network, production data, PKCE, Caddy or database access is performed.
E2E encryption is **not implemented or promised** by this proposal.

## Trust and visibility

Cloud sees every deliberately synced canonical field: body, metadata, confirmed Memory,
derived entities, timestamps, original descriptor and uploaded original bytes. It can
correlate device IDs, revisions, request sizes and account membership. Separate cloud-AI
consent permits the chosen content to be sent to the AI service. Sync consent alone does
not permit inference, training, embeddings or logging content. Today’s Cloud auto-index
behavior must be changed or fenced before using it for this transport.

Never-shared local-only data, including its Material ID and paths, stays on-device. Account
bootstrap queries reveal only account/device context and previously exposed paused IDs,
never enumerate private vault IDs. Previously shared bytes remain shared history when a
device disables sync; new private edits are never sent. The local-only label must explain
this distinction instead of promising remote erasure.

## Enforce at each boundary

1. Local typed adapter reads current policy immediately before actual egress, including
   file requests/retries and AI. Constructing an outbox record is not permission to send.
2. Server derives owner/device from authenticated credential, verifies active incarnation,
   checks current grant epoch, size/schema/cursor bounds and exact revision before write.
3. File storage validates ownership and current Material descriptor; hashes never grant
   cross-account access. Sessions bind owner/device/material/epoch, expire, and require
   integrity verification before atomic commit.
4. AI enqueue and worker execution both check the originating device's AI grant epoch and
   revocation, as well as tombstone state. Completed processing cannot be retroactively undone.
5. Pull projections cannot overwrite local-only Markdown or regress local known server revision.

Network requests in flight at revocation may have been emitted under valid consent.
Offline revocation stops local egress immediately; a remote fence takes effect only when
the server processes it. UI must distinguish pending from acknowledged revocation. Epochs
are monotonic; old grants and queued content cannot undo an acknowledged deny. A stolen
device possessing a valid credential requires account-level device revocation; a local
UI toggle on another device cannot guarantee the stolen copy is erased.

Per-device Material permission scope is Accepted, subordinate to account gates and device capabilities:
another device with its own consent may continue syncing/AI. Global stop-sharing, all-device
AI withdrawal, physical cloud erase and backup retention use the accepted defaults/ADR-0009–0015
and separate authenticated controls. A pause never silently deletes cloud or peer data.

## Future implementation requirements

- TLS verification and short-lived device bearer credentials; rotation/revoke/expiry and
  secure OS storage. Account auth/PKCE stays in the existing auth-contract work.
- PostgreSQL transactions enforce CAS + feed + idempotency receipt; owner/device-prefixed
  keys, cursor/snapshot owner binding, quota limits and stable machine-readable errors.
- Encryption at rest for DB/files/backups is a deploy/key-management requirement, not an
  outcome of SHA-256. E2E encryption would change server visibility, search, AI, dedup and
  recovery; it needs a separate ADR/key lifecycle, not a checkbox on this protocol.
- Redact bodies, filenames, tokens, full cursor and paths in logs. Diagnostics may record
  random request IDs/error codes/counts; local-only content never enters telemetry.
- Persist recovery journal before send; preserve candidate before accepting conflicting
  remote head. Crash tests for real filesystem/DB transactions are still required.
- Server retention/quotas cannot silently discard unacknowledged changes, conflict recovery
  candidates or tombstones. If a device is beyond retention, explicit snapshot recovery is
  mandatory. Garbage collection uses90-day tombstone/lease and account history-generation fencing (ADR-0012).

## Accepted policy and remaining implementation evidence

[Production defaults](sync-production-defaults.md) decide consent, erase, backup/Trash retention,
lease/GC fencing,32MiB files, conflict recovery, journal layout and version policy. Local-only
means both sync and AI prohibited; an explicitly AI-only item is not labelled local-only.
Already exposed opaque IDs can be used by a body-free deny control without revealing new content.

Destructive controls require recent account reauthentication; a sync bearer alone cannot erase
all cloud data/manage devices. Server restore must recover an external erase/revoke ledger and
rotate history generation before serving. Missing ledger fails closed. Metadata tombstones
and receipts must not retain erased bodies, including cached snapshot/conflict responses.

[Readiness checklist](sync-production-readiness.md) requires cross-language validators, real
DB/disk crash tests, adversarial ownership/session/file checks, at-rest encryption and backup
restore evidence. The simulator does not prove those properties or implement production sync.
