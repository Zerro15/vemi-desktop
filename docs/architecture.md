# Vemi Desktop: local-first foundation

Решение Богдана от 2026-10-02 (Issue #1): Codex поручено выполнить #1–#4;
ожидание отдельного ответа Гриши снято для этого прохода. Исходный M0 остаётся архивом.

```text
React/TypeScript → VemiApi → Tauri IPC → vemi-app → vemi-core ports
                                                    ↓ vemi-storage
                                        Markdown vault + SQLite index/state
```

Material — единица захвата, памяти и будущего sync. Task/Event/Note — производные
действия, привязанные к Material, а не замена исходной сущности. См.
[material-model.md](material-model.md) и [storage.md](storage.md).

Rust выполняет domain/storage/native операции; React отрисовывает UI и взаимодействие.
Типы UI генерируются из Rust DTO; UI не импортирует domain structs. Desktop работает
без аккаунта и интернета. SQLite не содержит бинарных оригиналов.

Cloud остаётся FastAPI + PostgreSQL + vemi-ai. Будущий sync/Cloud AI проходит только
через HTTPS FastAPI, с независимым явным согласием. Desktop не подключается к PostgreSQL.
Порты AnalysisProvider и SyncProvider не реализуют сеть в этом foundation; Noop анализ
не является качественной моделью. UI сообщает, что cloud/sync пока не поддерживаются.

## Перенос M0

Источник: `import/grisha-m0`, commit `065cee9fa0a898eef5a5d32a344386d9ba3ddf07`,
tree `e0e10a44b20c553037f70b661f7dc8de8c6b6a4f`, Author rybin.
Перенос идёт обычными PR от main: foundations → storage/domain → app/CLI → DTO → UI.
Один раз принимаем имена `vemi-*`: проект начинается, это исключает смешение brain/vemi.
Provenance исходных частей и адаптаций фиксируется в [migration.md](migration.md).

RawItem становится источником Material; Candidate — analysis/derived suggestion;
approve становится confirm memory/actions. UUIDv7, clocks, порты, test doubles,
SQLite WAL/migrations/transactions/audit и генерация DTO сохраняют удачные идеи M0.
Старые raw/task/event SQL схемы не выдаются за новый Material contract.

Telegram, relay, Google Calendar/Tasks, voice, scheduler, advanced agent, production
local LLM и semantic/vector search заморожены. PKCE, cloud auth, полный sync,
mobile, tray, hotkey, installer/updater требуют отдельного поручения.

FRONTEND-BRIEF отсутствует среди доступных refs исходного import; Material-first
решение из поручения сохранено. Исходные документы не становятся документацией main.


## Nearby protocol contract v1

This document fixes the sender wire shape and the version 1 semantic digest used by the future canonical transfer journal described in [PR #59](https://github.com/Zerro15/vemi-desktop/pull/59). It does not enable a listener, alter Vault storage, or make a durability claim.

### Wire request

The JSON object is strict and UTF-8 encoded:

```json
{
  "protocolVersion": 1,
  "transferId": "018f0f2a-7b2c-7abc-8abc-1234567890ab",
  "digestVersion": 1,
  "payload": { "kind": "text", "text": "Hello", "title": null }
}
```

`transferId` is a canonical lowercase UUID. Nullable properties are required and use explicit `null`; omitting them is invalid. `payload` is one of:

- `{"kind":"text","text":"...","title":null|string}`
- `{"kind":"url","url":"https://...","text":null|string,"title":null|string}`

The URL must pass Vemi's existing HTTP(S) URL validation, including no credentials. Text must be non-empty; text and title are exact Unicode strings and NUL is rejected. If title is `null`, the Desktop receiver supplies its own valid Material title before capture. If title is present, it must satisfy Vemi `Metadata::validate`: not blank after Rust Unicode whitespace trimming, no more than 200 Unicode scalar values, and no Unicode control characters. Nearby additionally rejects Unicode line/paragraph separators U+2028/U+2029 so the title stays single-line. Valid title bytes are preserved exactly, including surrounding whitespace; the digest does not trim them. The scalar bound implies at most 800 UTF-8 bytes for a valid title, and both limits are checked. Kotlin must count code points (not UTF-16 code units), use the exact Unicode White_Space ranges `0009–000D`, `0020`, `0085`, `00A0`, `1680`, `2000–200A`, `2028–2029`, `202F`, `205F`, `3000`, and reject Unicode General Category Cc plus U+2028/U+2029.

Other limits are 256 KiB for the entire JSON request, 128 KiB per text/caption and 4 KiB per URL, measured as UTF-8 bytes. Unknown and duplicate fields are rejected. Sender identity and receiver generation come only from authenticated local context; requests have no Material ID, path, metadata map, nonce, timestamp or transport headers. The only sender metadata included in this version is the optional title.

### Digest v1 bytes

SHA-256 hashes the following bytes, with no JSON serialization involved:

1. ASCII `vemi-nearby-semantic-payload` followed by `00`.
2. Digest version as unsigned 16-bit big-endian (`0001`).
3. Payload tag: `01` for Text, `02` for Url.
4. Optional title: `00` if absent; otherwise `01`, then a 32-bit big-endian UTF-8 byte length and exact UTF-8 bytes.
5. Text: 32-bit big-endian UTF-8 byte length and exact bytes.
6. URL: same length-prefixed URL bytes, then optional caption using the same optional-string encoding.

There is no Unicode normalization, URL normalization, trimming or case folding. A composed character and its decomposed spelling have different digests. Text and URL variants always differ. The digest covers the exact original accepted sender payload/title and is unaffected by later Material edits. Title validation changes the accepted input domain but does not change digest v1 encoding or any existing vector. Transport nonce, timestamp, signature, JSON field order, whitespace and HTTP metadata are outside the semantic payload. Each field has an explicit tag or length, preventing ambiguous concatenation.

`TransferStatus` values are `pending_acceptance`, `saved`, `deleted` and `recovery_required`. `TransferError` has stable codes including `invalid_request`, `unsupported_protocol_version`, `unsupported_digest_version`, `payload_too_large`, `transfer_id_conflict`, `recovery_required` and `sender_not_authorized`; only invalid-request errors carry a diagnostic detail.

Unsupported protocol or digest versions fail closed. The fixed Kotlin-portable vectors include full encoded bytes and lowercase SHA-256 in [nearby-protocol-vectors.json](nearby-protocol-vectors.json); Rust tests verify both values. Future versions must add new vectors and must never reinterpret v1 bytes.

### Retry binding

The storage key is `K = (receiverGeneration, authenticatedSenderIdentity, transferId)`. Generation is a canonical UUID; sender identity is the lowercase SHA-256 fingerprint of the authenticated stable sender key. A retry with the same K, digest version and digest is the same semantic request. The same K with a different digest is `TransferIdConflict`. A different authenticated identity or generation is a different K. Binding K/digest to a Material ID and making that binding durable belongs to a later storage implementation; this contract alone does not provide at-most-once persistence.

`TransferRequest::parse_json` is the only public constructor for opaque `ValidatedTransferRequest`; its fields are private. A future storage entry point must require this validated type, not raw `TransferRequest`/`SemanticPayload`. Directly constructed public `SemanticPayload` values re-run the same validation when encoded or hashed. Raw `TransferRequest` can be deserialized directly with Serde, but no public conversion to the storage type exists; this also prevents bypassing the wire-size check.

Existing Tauri command DTOs and generated UI bindings are unchanged. This module is a separate network contract and is not registered in the command dispatcher.
