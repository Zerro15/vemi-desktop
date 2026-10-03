# Sync conflict matrix — accepted V1

All detection uses `base_revision != current revision`, never client timestamps.
First accepted CAS supplies an ordered shared head; it does not declare the other user's
work disposable. Client preserves submitted candidate and any later local edit in a
durable explicit conflict store before updating a synced Markdown projection. Private or
paused Markdown is never replaced. Conflict candidates are local and not automatically
published. Their backup/retention is part of production conflict UX.

| Concurrent operations | Detection | V1 result | User sees | Loss allowed? |
|---|---|---|---|---|
| A edit / B edit | Same base, second CAS stale | Explicit conflict, retain both branches | Current cloud version + own recovery candidate; choose/merge explicitly | No |
| A edit / B delete | Same base, second CAS stale | Keep committed edit or tombstone; preserve rejected branch; no delete-wins shortcut | Compare edited content and deletion intent | No |
| A delete / B edit | Tombstone current or stale base | Never resurrect automatically; preserve edit | Deleted badge + recover edit as new Material / explicit future restore | No |
| A delete / B delete | Tombstone/current-base test | Tombstone converges; second deletion is harmless intent, preserved diagnostic conflict in model | Already deleted; production may collapse duplicate delete intent | No source/original purge |
| metadata / metadata | Whole-Material CAS | Explicit conflict even for disjoint fields in V1 | Both field sets; later verified field merge may help | No |
| confirmed Memory / reanalysis | Separate ownership of data | Memory stays canonical; analysis only updates cache/proposal | Existing confirmed text and new suggestions | No |
| original descriptor / metadata | CAS on canonical descriptor and metadata | Explicit conflict if both changed; unchanged descriptor never retransfers bytes | File status separate from metadata conflict | No |
| permissions / pending upload | Local send gate + server epoch at init/commit | Cancel unsent bytes; fence stale session after denial receipt | Paused/cancelling; already sent bytes may remain | No new unauthorized egress; cannot retract prior bytes |
| local-only / remote snapshot | Local policy check | Ignore remote overwrite; exclude exposed paused IDs from pull | Local-only remains local | No |
| old receipt / newer local edit | Pending change ID and candidate hash | Mark old revision acknowledged, keep newer edit and queue new CAS | Edit remains visible; conflict if remote changed meanwhile | No |
| stale feed page / newer observed head | Start cursor + per-Material revision | Ignore/retry stale page; never regress revision | No interruption | No |
| file missing / remote delete | Availability differs from tombstone | Missing bytes are repair state, not delete | Recover/download original if authorized | No implicit delete |

Conflict resolution creates a **new** change ID with latest head as base after explicit
user choice. Retry old change ID cannot resolve a conflict. V1 does not auto-restore a
tombstoned ID; recovery as a new Material keeps provenance. Restore-in-place requires a
future reviewed operation; V1 Trash lasts 30 days and restores a new UUID with grants OFF. Whole-Material CAS is conservative: false conflicts are
acceptable while silent overwrite is not.

Convergence means active consenting replicas eventually agree on the committed server
head after network heals and queued work reaches accepted/conflict terminal outcomes.
Local recovery candidates remain visible until resolution; it does not mean deleting
unresolved candidates to make all local files byte-identical. Paused/local-only Materials
are intentionally outside this convergence condition.

Accepted UX/retention: [defaults](sync-production-defaults.md), ADR-0013. Unresolved candidates are bounded by 10k/1GiB backpressure, never age-evicted; resolved candidates persist30d. Disjoint fields/tags still conflict in V1. Pause is device-local; other consenting devices continue.
