# Material transport v1 — accepted design

Status: **Accepted design**, 2026-10-03; executable production schemas remain #14. Versioned network vocabulary independent of Rust domain structs,
Python ORM/Pydantic models, Markdown front matter, SQLite schema and Tauri UI DTOs.
No production serializer or endpoint is added by this document.

## MaterialEnvelopeV1

| Field | Meaning / V1 rule |
|---|---|
| schema_version | Integer 1. Unknown major or required field fails closed; no best-effort write |
| material_id | Stable UUID shared across devices after explicit publication; current UUIDv7 accepted, UUID4 legacy mapping is explicit |
| device_id | Originating registered device; authenticated context must match for a write |
| revision | Positive server revision, distinct from local u32 revision; bounded safe integer <=2^53-1 |
| created_at / updated_at | UTC RFC3339 provenance, never conflict order; creation immutable after first commit |
| data.kind | text / url / pdf / image / file |
| data.body / url | Canonical UTF-8 Markdown body; explicit optional http(s) URL, no remote fetch implied |
| data.metadata | title, category?, project?, tags; versioned field set, bounded strings/lists |
| data.confirmed_memory | null or user-confirmed text/metadata/time; never filled/replaced by AI automatically |
| data.derived_entities | User-confirmed Task/Event/Note with stable id, source Material id, kind, title and versioned optional fields; not automatic external actions |
| data.deleted_at | null or UTC tombstone time; does not remove originals or authorize purge |
| data.original | null or {sha256, size, mime, name}; no local path, file_ref, URL credential or bucket key |
| analysis | Always null in baseline sync V1. Reserved explicit extension; analysis recommendations are rebuildable and not transported by default |
| storage_permissions | Origin grant provenance {sync_allowed, cloud_ai_allowed, epoch}; not an authorization source for another device/AI worker |
| hashes.canonical_sha256 | SHA-256 over normalized canonical `data`; not a hash of the entire local Markdown source/file |

Separate optional AI results travel through the AI boundary and cannot update Memory.
Embeddings, FTS rows, extraction caches, transient statuses, errors, upload offsets,
outbox, cursor, local_revision, remote_etag, local paths and credentials never belong
in canonical Material transport. Operational state is device-private and rebuildable
only where explicitly stated; outbox identity and recovery checkpoints are durable.

`MaterialChangeV1 = {schema_version, change_id, base_revision, epoch, envelope}`.
Client `change_id` is a unique UUID. `base_revision=0` only creates a missing Material;
otherwise it must equal current server revision. Candidate revision is base+1; server
checks it then assigns the same next value. Transport `revision` is **not** copied from
the local source `revision`. Change ID and the entire payload stay immutable after send.

V1 rejects unknown mutation fields; additive read fields require a negotiated capability
or major version. Do not deserialize a newer full snapshot into an older lossy struct and
send it back. Unsupported kinds/extensions return `unsupported_contract`; retain local data.
No automatic server-first migration of legacy Cloud IDs or ownership is implied.

## Hashes and integrity

Hash canonical bytes with deterministic compact UTF-8 JSON, ASCII object keys sorted,
no whitespace, no Unicode normalization, no NaN/Infinity/floats, bounded JSON integers
within ±(2^53-1), strings as Unicode scalar values. Lists preserve order; tags are not
silently sorted. Absent versus null is fixed by V1 field definitions. The simulator uses
Python compact sorted JSON for its typed fixtures. Production Rust/Python implementations
must share golden vectors including Unicode and optional fields before adoption; this
document does not claim a complete production schema validator.

Original `sha256` is over the original bytes, unrelated to canonical JSON hash. Idempotency
fingerprint covers the complete change payload, including epoch and base, not just body.
Hash is an integrity/dedup key, never proof of ownership, encryption or authorization.

## Mapping and drift checks

| Current source | Required mapping / unresolved point |
|---|---|
| Desktop Material UUIDv7, local revision | Preserve ID, separately track last server revision; don't reinterpret local CAS as remote CAS |
| Desktop Markdown snapshot | Parse canonical fields only; omit local policy serialization, paths/index/analysis cache from `data` |
| Desktop originalRef | Resolve inside local vault, calculate descriptor; never send its path |
| Desktop analysis + confirmed/actions | Omit rebuildable analysis; preserve confirmed user state and stable derived IDs |
| Cloud text/link/document/image | text->text, link->url; distinguish PDF from arbitrary document by verified MIME/descriptor; no lossy fallback for `file` |
| Cloud user_id/status/analysis/memory | Owner comes from auth. needs_review must not erase confirmation. Mapping missing Memory text/actions requires explicit migration/version decision |
| Cloud DELETE and uuid4 | Existing hard-delete cannot implement sync tombstones; owned legacy IDs may be preserved, collision/migration must be explicit |
| Web hand-maintained Material type | Use generated/validated transport bindings for sync; existing API stays separate until adapted |

Executable model has no imports from product crates or services. Its validator checks the
outer V1 shape, IDs, hash and major version, while typed fixtures exercise canonical fields.
It does **not** replace generated runtime validators, migrations, full schema conformance
or cross-language golden tests. Those form the first production contract task.

## Session context and evolution (accepted)

[Production defaults](sync-production-defaults.md) and ADR-0012/0015 require a separate
request/response context: history_generation, device_incarnation, account policy epoch and
negotiated schema version. This context is not an owner_id supplied by client or canonical
Material data. The network model covers one generation; lifecycle model checks expiry barriers.

Never convert a missing previously-published ID into base_revision=0 after GC/restore. Durable
ever-published provenance survives index rebuild; missing provenance quarantines publication.
Account defaults apply to new captures only. Unknown canonical write fields reject; additive
read-only operational fields can be ignored. Unsupported canonical records remain read-only
with lossless preservation, not lossy roundtripping. Support previous major at least180 days
after new stable release except a documented security emergency; see defaults for migration.
