# Vemi sync protocol: accepted V1 design and executable model

Status: **Accepted design**, 2026-10-03, [desktop #12](https://github.com/Zerro15/vemi-desktop/issues/12).
This is a protocol design plus an isolated simulator. No production endpoint,
Desktop network adapter, PKCE, database migration or deployment is introduced.
ADR-0005 and ADR-0009–0015 are Accepted; other audit ADRs remain Proposed.
[Production defaults](sync-production-defaults.md) define normative consent, erase, retention,
lifecycle, recovery, versioning and UX. [Readiness gates](sync-production-readiness.md) separate
accepted design from implementation and release evidence.

## Existing boundary and model choice

Desktop Markdown is canonical local user data; originals are ordinary files. SQLite
contains an index and operational state, including full text snapshots. Current local
`revision` is u32 CAS, not a shared server revision. `remote_etag` is unused; runtime
sync is unsupported. Cloud FastAPI/PostgreSQL presently has neither CAS nor tombstones.
See [transport](material-transport-v1.md) for adapters; current REST CRUD is **not** a sync API.

Choose a hybrid: per-account append-only committed change feed + immutable paged
snapshot at a watermark + per-Material optimistic CAS. Reasons: simple serial conflict
point, retry receipts, efficient incremental pull and bounded bootstrap pagination.
Pure snapshots lose intermediate acknowledgements; naive CRUD/timestamps lose concurrent
edits; CRDT/field merge adds unresolved semantics for Memory, deletes and permissions.
No wall-clock timestamp chooses a winner. The first valid CAS commit establishes the
head; competing candidate remains available for explicit resolution.

```mermaid
sequenceDiagram
  participant D as Device / durable local journal
  participant S as Authenticated FastAPI sync boundary
  D->>S: permission epoch (explicit consent)
  D->>S: change_id + base_revision + immutable candidate
  S->>S: owner/device check + permission + CAS + receipt/feed transaction
  S-->>D: committed revision OR explicit conflict + current head
  D->>D: persist receipt / preserve candidate / local projection
  D->>S: changes after opaque cursor, with paused IDs excluded
  S-->>D: ordered page + next cursor
  D->>D: atomic page application + durable cursor
  D->>S: acknowledge cursor (retryable)
```

## Invariants and their scope

| Invariant | Enforcement and executable evidence |
|---|---|
| Never disclose never-shared local-only Material | Both flags default false; no ID/body/file control is emitted for such a Material; scenario 12 |
| `syncAllowed=false` blocks sync, independent of AI | Egress checks for push/file; pull excludes previously shared paused IDs; remote application refuses local-only; scenarios 11, AI-only, pause/resume |
| `cloudAiAllowed=false` blocks cloud AI | Separate explicit request + device policy epoch at send, server admission and worker execution; scenario 13 and revocation test |
| Analysis preserves confirmed Memory/actions | Analysis is device-derived, absent from canonical writes; scenario 20 |
| Deletion is a tombstone | Tombstone is canonical; no physical purge/implicit resurrection; scenarios 3, 16, 17 and delete/edit tests |
| Duplicate delivery is harmless | Durable `(owner, device, change_id) -> payload hash + receipt`; scenarios 4, 5 |
| Sync is idempotent | Same change bytes repeat original result; changed bytes under same key reject; scenarios 4, 8, key-reuse |
| Stale client cannot overwrite new revision | Exact `base_revision` CAS; unsupported schema rejects; scenario 9 |
| Network failure cannot corrupt local vault | No removal of local canonical source on send; pending candidates survive crash; scenarios 7, 8, 19 |
| Server is never truth for local-only | Receiving a page cannot overwrite paused/private Markdown; local-only remote-snapshot test |

“Never leaves” concerns bytes authored on the device while consent is absent. Revoking
consent cannot retroactively retract bytes already transmitted with consent. Data already
shared may still exist on the server and other devices. See [security](sync-security.md).
The simulator checks a bounded executable model, not a proof of production storage,
cryptography, real concurrency, complete network partitions or every possible schedule.

## Devices and identity

- Server allocates a fresh device UUID on account-authenticated registration, separate from
  account/user UUID and the local installation identifier. Clients cannot request reuse of
  a historical device UUID after registry retention.
  Simulator uses seed-derived UUIDs solely for replay; production must use fresh IDs.
- Registration requires a future account-authenticated capability. Issue #43 owns the
  native auth contract; this design does not implement PKCE. Bearer credential binds
  owner, device UUID and credential incarnation; payload cannot choose an owner.
- Server tracks registration/revocation, credential incarnation, last acknowledged
  cursor and last authenticated contact. `last_seen_at` is diagnostics, never conflict order.
- Explicit new-device bootstrap obtains a consistent account snapshot, then changes
  after the snapshot watermark. Downloading a cloud dataset requires user opt-in;
  received records are initially read-only (sync and AI false). Per-Material consent is a
  separate local action before ongoing sync; it refreshes a snapshot so interim changes
  are not skipped. Existing local-only IDs are protected.
- Lost/stolen device: revoke server credential, stop future reads/writes and queued AI;
  already downloaded bytes cannot be remotely erased by this protocol.
- Reinstall: new device UUID/credential; restore Markdown as local data, then reconcile
  by ID/revision/hash. Do not restore old tokens or assume reconstructed SQLite is a journal.
- Cloned device state: identical credentials are indistinguishable until revocation.
  Reused change ID with different bytes is rejected. Register a new incarnation/device
  and invalidate the old credential before continuing a known cloned installation.

## Durable change and cursor rules

The server assigns a strictly increasing per-account `server_seq` to each accepted
change. Per-Material `revision` increments by exactly one. A transaction must commit
head, append event and idempotency receipt together. Response loss never changes the
result of a retry. Conflict receipts are stable too; a retry is not a new resolution.

The device journals immutable `MaterialChangeV1` bytes and ID **before send**. One change
per Material may be in flight; later local edits remain in Markdown. Unsent operations
may be coalesced with new IDs. A receipt for an older candidate must not clear a later
edit or rewind an already observed head. A conflict preserves the submitted branch and
any later local edit before adopting the current cloud head on a sync-enabled device.

Operational recovery journal/checkpoints must survive a disposable index rebuild.
Chosen layout: `.sync-state/journal.sqlite` durable outbox, receipts, cursor and recovery
references, separate from the search index (ADR-0015). The model
uses separate durable dictionaries. If that journal is missing, quarantine unsent
work and reconcile a fresh snapshot; **never** manufacture a new base or retry ID.

Pull pages are ordered, bounded (<=100 events / <=2MiB), opaque owner-bound
cursors. Cursor advancement covers scanned events, including locally paused exclusions,
without returning excluded content. Device applies a whole page and cursor atomically;
only then sends retryable ack. Server caps ack to a cursor issued to the current device
credential incarnation. That is not proof of disk persistence: the authenticated client
is responsible for acknowledging only after durable application. Duplicate/older pages
cannot rewind the cursor. Out-of-order
pages are ignored/retried, not skipped forward. Local change batches return per-item
results; one conflict does not roll back independent Materials. V1 uses full canonical
snapshots for changes, not arbitrary field patches. Accepted push cap: 50 changes / 2MiB; individual canonical envelope <=2MiB.

After retention expires a cursor, server responds `cursor_expired`: stable snapshot
token + paged rows at watermark, then incremental feed. Snapshot pages remain stable
while new writes occur; a page offset counts scanned rows, even excluded ones. Snapshot
must contain tombstones and never delete local unknown/unsent records just because they
are absent remotely. Pause/resume also requires snapshot/head refresh for skipped IDs.
Tombstones last at least 90 days, Trash content 30 days; purge fences old write generations
and forces snapshot reconciliation. See ADR-0012/0015 and the defaults. The network simulator
retains history; the complementary lifecycle model exercises logical expiry/GC barriers.
Neither models real PostgreSQL compaction or disk durability.

## Permission transitions

Policies are per Material **on the authorizing device**. Receiving an envelope does not
grant new permissions. Account-wide stop-sharing and cloud erase are separate operations.
This is Accepted (ADR-0009), subordinate to account gates and device capabilities.
Per-device pause does not stop another consenting device. Account-wide stop is a separate
epoch-fenced operation. Local-only overrides BOTH grants; AI-only is explicitly not local-only.

| Transition | Local queue / files / AI | Cloud and another device |
|---|---|---|
| sync false -> true | Explicit consent, fresh monotonic epoch; queue latest canonical data; snapshot if previously shared | Create/update cloud copy by CAS; no implicit AI grant |
| sync true -> false | Stop new push/download/upload; cancel unsent work, keep local edits; emit body-free deny fence only for previously exposed ID | Existing cloud copy remains; other device keeps its independent permission; no erase implied |
| AI false -> true | Permit explicit AI requests after grant epoch; do not auto-enqueue content | Does not permit sync or automatic background AI |
| AI true -> false | Stop new AI egress, cancel local queued requests; send deny fence if ID was exposed | Worker rechecks epoch; queued old jobs stop after server receives fence. Already processed/transmitted data is not undone |

Control endpoint accepts only higher epochs, exact duplicates are harmless, same epoch
with changed permissions rejects. Old delayed grant cannot undo a newer denial. Content
operations must carry the same epoch as the active server device grant. Permission
messages may reorder: content rejected as `permission` stays durable and retries after
grant; changing an epoch freezes/discards old unsent payloads, never silently relabels them.
Minimal denial/device-revocation/cloud-delete controls are not content sync and remain
available when sync is disabled. Never disclose even an ID for a never-shared private item.

“Delete from cloud” is a separate confirmed account-wide ID fence (ADR-0010): hide content
immediately, purge active copies within 24h, expire backups within 31 days. No erase grace/undo;
ordinary Delete uses 30-day Trash. Preserve peer local sources, invalidate old jobs/snapshots
and do not automatically republish absent IDs. Erase is not implemented by toggling sync.
Logical tombstones retain no user payload after Trash retention and last at least 90 days.

## Originals

Canonical descriptor contains SHA-256, byte size, MIME and display name; no absolute
local path, token or cloud bucket key. Metadata is committed first with attachment
availability `missing/pending` in operational state. File session binds owner, device,
material, permission epoch, descriptor and expiry. Server validates current reference
and permission at init **and commit**. Commit is atomic only after size/hash verification.

V1 accepted limit is 32MiB (current Desktop bound). Use an idempotent whole-object PUT
with a reusable session; retry restarts bytes. This provides session resume, not byte-offset
resume. Interrupted/wrong hash uploads never become committed files. Chunking/multipart is
deferred until a measured larger-file need; larger originals are explicit unsupported errors.
Same-owner content-hash deduplication avoids repeated upload. Never reveal cross-owner hash
existence. Unchanged descriptor means metadata/Markdown edit sends no binary again.

Server missing blob: preserve metadata, mark unavailable; repair from an authorized device
still holding bytes or show recovery action. Client missing blob: show missing state and
download only with sync consent; do not delete Material. Neither missing file nor missing
directory implies a tombstone. A tombstone or revoked permission invalidates pending sessions.
Active canonical originals must be durably stored in production; calling them a cache does
not license their destruction. The simulator models loss to test repair, not storage SLA.

## Accepted FastAPI boundary design (no endpoints implemented)

All routes below require TLS, authenticated owner, registered active device credential;
device registration/revocation require the account capability. Owner is never a body field.
Common errors: 401 invalid/expired auth, 403 revoked/permission, 404 unknown owned object,
413 cap exceeded, 422 invalid schema/hash, 426 unsupported version, 429 retry-after, 503 retry.

| Endpoint | Request -> response | Idempotency / concurrency / pagination |
|---|---|---|
| POST /devices | local installation attributes + registration request ID -> fresh server-allocated device UUID and bound credential descriptor | Account-auth; idempotent registration within its window; reinstallation never accepts a requested historical device UUID; no PKCE implementation |
| DELETE /devices/{id} | revoke -> receipt | Account-auth, idempotent; future access/queued jobs denied; no remote erase |
| PUT /sync/permissions/{id} | epoch, syncAllowed, cloudAiAllowed -> epoch receipt | Device-bound grant; monotonic epoch, same-epoch mismatch 409; no body/title/files |
| POST /sync/changes | V1 changes[] -> per-change accepted revision/seq or conflict + current | Atomic head/feed/receipt per item; exact base CAS; stable change ID; same ID/different bytes 409 |
| POST /sync/changes/query | cursor, limit, paused ID exclusions -> events[], next cursor | Read-only query; body avoids leaking cursor/IDs via URL logs; ordered bounded page; expired cursor 410 |
| POST /sync/snapshot/query | token?, offset?, limit, exclusions -> rows[], token, next, watermark | Immutable owner/device-bound snapshot; expired token 410 requires restart; no local deletion by absence |
| POST /sync/ack | applied cursor -> receipt | Max acknowledged sequence only; future/out-of-owner cursor rejects; duplicates harmless |
| POST /sync/files/init | Material ID, descriptor, epoch -> session, present, expiry | Owner-scoped dedup; reference and grant checked; repeat same inputs resumes session; stale reference 409 |
| PUT /sync/files/{session} | bounded bytes + integrity descriptor -> committed receipt | Whole-object replay safe; verify size/hash and current permission/reference; expired session 410 |
| GET /sync/files/by-material/{id} | epoch, current descriptor proof -> bytes/availability | Ownership, active Material and local consent; 404 missing blob retains metadata; bound byte limit |

Conflicts have stable machine codes and complete recovery candidates; never return a
successful replacement for stale revision. Production batching, quotas, backoff/jitter,
transaction isolation and atomic recovery need implementation-specific integration tests.

## Performance model

Let N be Materials, C retained changes, K new changes, B canonical bytes, F new binary bytes.
First snapshot costs O(N+B), incremental pull O(log C+K) with an `(owner,seq)` index;
server per-item CAS O(log N) plus durable append. Clients should apply O(K), not scan the
entire vault. Current `Vault::refresh` scans everything on ordinary operations; adapting
that naively could cost O(N*K). This is a production-client gate, not hidden by this model.

| Materials | Snapshot pages at 100 | Payload at 2KiB/Material (excludes originals/TLS) | 100 incremental changes |
|---:|---:|---:|---:|
| 1,000 | 10 | ~1.95MiB | ~0.20MiB + O(100) apply |
| 10,000 | 100 | ~19.53MiB | same payload + indexed lookup |
| 100,000 | 1,000 | ~195.31MiB | same payload + indexed lookup |

Many tiny changes are dominated by fsync/DB transactions and receipt/feed retention;
batch across independent Materials, never weaken atomicity. Large originals dominate
bandwidth and temporary-disk quota: 1,000 x32MiB is 31.25GiB regardless of tiny metadata.
Use bounded concurrency and per-owner quotas; object transfer stays outside change pages.
The simulator copies snapshots in memory and retains history/conflicts; it is intentionally
O(N+C+pending bytes), unsuitable as production performance evidence. See its [README](../tools/sync-simulator/README.md).

## Mandatory session/generation boundary

Network model transitions operate inside one valid authenticated history generation. Production
#14 adds request context `history_generation`, `device_incarnation`, account policy epoch and
negotiated canonical version; they are not canonical Material body fields. Every response,
page, receipt and file/AI operation binds that context. Reject old context before receipt or
base=0 lookup. Registration/login is not a completed snapshot/write lease.

GC/restore rotates generation, invalidates snapshots/sessions/jobs and requires durable fresh
bootstrap; local previously-published IDs missing remotely become recovery, never inferred
creates. Read-only imported copies do not follow later cloud changes unless user explicitly
subscribes. Delayed pull/snapshot response after local opt-out is not applied/acked.

Permission-denied retry can return a body-free terminal outcome/revision for its existing
immutable change ID; conflict content requires renewed permission and head refresh. Device
revocation denies receipt queries too. Receipt outcome stays stable; its content projection
may be redacted by privacy policy. New account/material destructive controls and snapshot
handshake must be specified/validated in #14 and implemented by #50/#51, not inferred from
current CRUD. Numeric retention, Trash, failure UX and version support are in defaults.
