# Deterministic Vemi sync simulator

Standalone Python 3.12+ standard-library model for [desktop #12](https://github.com/Zerro15/vemi-desktop/issues/12).
No product imports, sockets, credentials, external dependencies, staging or filesystem
vault access. Tests use synthetic strings/bytes and in-memory durable/volatile projections.

```powershell
python -m unittest discover -s tools/sync-simulator -v
python tools/sync-simulator/run.py --seed 8128
```

Run from the repository root. Each randomized subtest includes its explicit seed;
`run.py --seed N` replays the same device count, actions and packet trace with a SHA-256
trace digest. No wall clock, unseeded randomness or UUID randomness determines outcomes.
Device count is 2–5; network has deterministic latency, loss, duplicate and reordering.
Devices can go offline, crash and restart. A crash discards the index, retains Markdown,
original bytes and the separate recovery journal; responses delivered while crashed drop.

## Coverage

Current suite: 65 tests, including 20 numbered scenarios and 100 seeded model runs.

Tests 01–20 correspond exactly to the twenty requested scenarios: create/receive,
offline concurrent edits, delete/edit, duplicate push/pull, reorder, two ack crash points,
stale CAS, concurrent create, permission revoke, local-only, AI denial, interrupted upload,
dedup, tombstones, stale device bootstrap, missing server original, SQLite rebuild and
confirmed Memory surviving reanalysis.

Additional tests cover AI-only consent, revoked devices, epoch fencing, invalid schema/key
reuse, private snapshot protection, edits while receipts are in flight, ownership, snapshot
pages concurrent with writes, paused cursor resume, delete/edit preservation, delete/delete,
explicit bootstrap choice and stale upload references. Seeded model tests exercise 100
seeds x5 rounds over 2–5 devices and check authored edits exist in the accepted log or
explicit recovery candidates, committed-head convergence, idempotency and tombstones.
Invariant checks cover authorization at egress and monotonic committed revisions. A replay
test checks identical seed -> identical network trace hash.

## Representation and limits

- `Server`: owner-scoped Materials/feed/receipts, authenticated device registry, policy
  epochs, immutable paged snapshots, bounded file sessions, owner-scoped blobs, AI queue.
- `Device`: abstract Markdown canonical state + disposable index + durable outbox/cursor/
  recovery conflicts. No existing Rust storage implementation is called or changed.
- `Simulation`: logical event scheduler, seeded fault injection, audit of content egress.
- V1 envelopes are plain transport records, never serialized production database structs.

Atomic dictionary transitions are **assumptions to implement**, not evidence of real
filesystem fsync/rename, SQLite transaction recovery, Postgres races, storage loss, token
security or encryption. The model has no process parallelism; it explores event schedules.
AI is only a permission-controlled queue, not inference. File retry restarts whole bounded
objects; it does not implement multipart or byte-offset resume. Snapshot/feed/conflicts are
retained in memory; this is not a performance implementation. Contract validation covers
outer shape and model fixtures; full cross-language schema/golden vectors remain follow-up.

## Design failures prevented during modeling

1. A cursor advanced while a Material was paused can skip remote edits forever on resume.
   Resume now requests a fresh snapshot; test `pause_read_and_resume_after_skipped_cursor`.
2. A delayed old receipt could otherwise discard a newer local edit or observed remote head.
   Stable in-flight IDs, preserved working candidates and revision checks prevent that.
3. Old permission grants/queued uploads can arrive after denial. Monotonic permission epoch
   plus send/commit gates reject them; `denied_epoch_delivered_before_old_content` verifies it.
4. Independent review found unknown nested fields accepted by the initial model validator
   and a string `"false"` treated as a true policy flag. Strict nested/control validation and
   real-boolean authorization now reject these cases; dedicated regressions cover both.
5. Final review found received envelopes enabled sync implicitly. Imports now default to
   read-only; ongoing sync requires explicit local consent. Permission retries return a
   receipt and acks cannot exceed the cursor issued to that device incarnation.

These are counterexamples to naive proposed sync rules, **not claims of defects in a current
production sync implementation** (none exists). No model-only passing result licenses deploy.

See [protocol](../../docs/sync-protocol.md), [transport](../../docs/material-transport-v1.md),
[conflicts](../../docs/conflict-matrix.md), [privacy](../../docs/sync-security.md).

## Accepted lifecycle policies (2026-10-03)

`lifecycle.py` / `test_lifecycle.py` extend validation with a deterministic logical-day
model for generation fencing, device leases, bounded recovery state, expiry/erase and
restore barriers. It complements the network/CAS simulator; it is not a production GC
implementation or an integrated disk/network proof. Synthetic authenticated snapshot
completion is an assumption, as are independent recovery-ledger availability and atomicity.
No replica dataset, wall clock, filesystem vault, backup or real auth is used.

Regressions cover delayed pull/snapshot after local opt-out and content-free retry outcome
after permission denial. Size fixtures cover zero bytes,32MiB and32MiB+1 without allocation.
See [defaults](../../docs/sync-production-defaults.md) and [readiness](../../docs/sync-production-readiness.md).
