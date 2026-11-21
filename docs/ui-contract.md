# UI contract v1

Rust DTO (`vemi-contract`) → Specta → `bindings/types.ts`. Domain structs не импортируются
в React. Regenerate: `cd rust; cargo run -p vemi-contract --example export-bindings`;
CI `--check` сравнивает байты и отвергает drift. DTO работают в camelCase, enums snake_case,
UUID strings, RFC3339 UTC timestamps, positive u32 revision; errors `{code,message}`.

VemiApi — интерфейс React. TauriApi передаёт typed CommandRequest в `vemi_command`
через invoke, получает tagged CommandResponse. Будущий WebApi обернёт FastAPI HTTP;
HTTP auth/cloud capabilities — отдельный scope, не реализованный Desktop client.
React получает VemiApi через prop и не зависит от транспорта.

| Request command | Payload/result |
| --- | --- |
| capture_text / capture_url | metadata + body (+ url) → Material |
| capture_file | metadata only; native OS dialog → copy → Material; cancelled error |
| get_material | id → Material (включая tombstone для диагностики) |
| list_materials | offset, limit 1–100, memoryOnly → items/nextOffset; deleted скрыты |
| update_material | id, expectedRevision, metadata → Material |
| delete_material | id, expectedRevision → tombstone; originals retained |
| confirm_material | id, expectedRevision, user text/metadata/actions → Memory |
| reanalyze_material | id, expectedRevision → analysis only; user values retained |
| search_materials | literal FTS phrase with prefix on the last token (≥3 Unicode letters/digits), limit → items; shorter final tokens use exact search; no semantic model |
| get_storage_policy / set_storage_policy | policy snapshot/revision; independent consent flags |
| request_ai_processing | Local Noop; Cloud permission_denied or not_supported |
| inspect_original | id → name/byte count/optional ≤4 KiB escaped text preview; no arbitrary paths |
| status | contractVersion/offline/syncSupported/cloudAiSupported/localAiProvider |

Material DTO: id/kind/revision/timestamps/tombstone, metadata/body/url/originalRef,
analysis, confirmed memory, actions, policy, syncState/remoteEtag. originalRef — stable
relative reference, UI не превращает его в произвольный filesystem request.
File path получает только Rust из native dialog; нет UI `path` field или arbitrary read/open.
PDF/image originals не передаются целиком в JSON и не исполняются внешней программой.

Mutations CAS: stale revision → conflict; UI предлагает reload без перезаписи правок.
Pagination: full page имеет possible nextOffset; пустая следующая страница завершает список.
Search ограничен 100 results в foundation. Provider labels честно отличают Noop от модели.
Поиск применяет NFC и нормализует `ё/Ё` в `е/Е` в запросе и производном FTS индексе. Пустой ввод
или ввод без слов возвращает пустой список; пользовательские FTS операторы не исполняются.

События native bridge: `material:changed`, `analysis:ready` → MaterialChanged{id,revision};
`error` → CommandError. `sync:progress` → SyncProgress зарезервирован; fake progress не emit.
Подписки снимаются при unmount. Ошибки не включают SQL или абсолютные пользовательские paths.

Storage operations are separate typed commands. `check` uses the existing open Vault and
SQLite connection for a read-only doctor pass; it does not repair or checkpoint the index.
The UI receives only grouped safe categories and a material count. `backup` opens a native
folder picker, then calls the existing Rust backup implementation while the Vault writer
lock remains held. The destination is a new timestamped folder; source files are checksummed
and verified before the manifest is published. The UI never receives filesystem paths.

## Календарь предложенных действий

Native Desktop явно выбирает системную часовую зону для относительных сроков задач.
«Завтра», дни недели и выходные считаются от локальной даты в момент анализа.
«Через N часов/дней» сохраняет расчёт по истёкшему времени в UTC, а дата срока
берётся в выбранной зоне на момент окончания интервала. CLI использует календарь UTC.
Явные даты сохраняют прежнюю интерпретацию, включая даты без указанного года.

Срок задачи `due` передаётся как дата `YYYY-MM-DD`. У «позвонить завтра в 15:00»
предлагается только дата, а исходная фраза сохраняется в `evidence`.
Предложенные события по-прежнему интерпретируются и отображаются в UTC.
Их `start` и `end` передаются как моменты времени RFC3339.

## Alpha UI
`inboxOnly` (optional false) фильтрует неподтверждённые материалы до pagination.
UI хранит capture/edit drafts локально в WebView; revision черновика сохраняется для CAS.
Будущие consent controls и Noop reanalysis скрыты до появления работающего provider.
UI отображает безопасные сообщения по allowlist error code.
