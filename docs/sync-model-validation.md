# Sync model validation — 2026-10-02

Scope: Proposed protocol and isolated deterministic simulator, [desktop #12](https://github.com/Zerro15/vemi-desktop/issues/12).
Product/staging/production code and current data stores are outside the change.

- Local Python 3.14.4: `python -m unittest discover -s tools/sync-simulator -v` — 46 tests pass.
- Includes the 20 required scenarios, 100 deterministic seeds x5 rounds over 2–5 devices,
  loss/duplication/reorder/offline/crash, preserved competing edits and healed convergence.
- Replay seed 8128 is tested twice for identical trace; seed is printed by CLI and by
  failing model subtests. Current algorithm uses only injected RNG/logical time/IDs.
- `node scripts/check-docs.mjs` and `git diff --check` pass locally.
- New GitHub workflow runs the suite and seed 8128 on Linux and Windows / Python 3.12.
  Exact PR CI status is reported in GitHub, not inferred from local success.

Read-only Explorer confirmed local revision != server revision, CAS/tombstone semantics,
independent consent, preserved Memory/actions, stable local original refs, non-portable
Cloud delete/reanalysis behavior and missing production sync state.

Read-only Reviewer found two concrete model validator defects: unknown nested fields
were accepted, and control flags accepted truthy strings. Both fixed with explicit
schema/type checks and regression tests. Reviewer reran 43 tests and confirmed the
last policy blocker resolved. No product endpoint vulnerability is inferred from these
model defects; there are no new production endpoints.

Final independent review before merge found auto-granted sync on received envelopes.
Fixed: read-only imports default both flags false; test actors explicitly authorize
per-Material sync. Added receipt on exact permission retry and bounded ack to issued
device-incarnation cursors. Three dedicated regressions cover these corrections.

Limits: finite schedules, in-memory atomic transitions, simulated auth tuples. This does
not prove real disk/DB crash durability, token security, E2E encryption, schema migration
compatibility or performance. Old cursors are expired by a model marker; history remains
retained so production garbage collection is not validated. [Protocol](sync-protocol.md)
records those obligations and proposed product decisions.

## Explicit future work and dependencies

1. Accept #12 decisions, then [Desktop #14](https://github.com/Zerro15/vemi-desktop/issues/14): versioned production contract, adapters and golden vectors.
2. [Backend #50](https://github.com/Zerro15/vemi-backend/issues/50): device registration/revoke; depends on contract and existing auth contract #43.
3. [Backend #51](https://github.com/Zerro15/vemi-backend/issues/51): transactional FastAPI feed/CAS/snapshot; depends on contract and device boundary.
4. [Backend #52](https://github.com/Zerro15/vemi-backend/issues/52): original transfer/integrity/permission fencing; depends on service/device/contract.
5. [Desktop #15](https://github.com/Zerro15/vemi-desktop/issues/15): consent-aware adapter/durable journal and actual vault fault tests; depends on those boundaries.
6. [Desktop #16](https://github.com/Zerro15/vemi-desktop/issues/16): conflict and permission UX, including explicit cloud-copy semantics.

All are future human tasks in backlog, unassigned; the design request does not authorize
their implementation. Existing backend API audit #44 and native auth contract #43 are reused.
