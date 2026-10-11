# ADR Nearby-001: canonical journal before Material publication

Статус: выбранное направление RFC, production implementation не начата. Связанные документы: [RFC](../nearby-mvp-rfc.md), [reliability](../nearby-reliability.md). Решение принято после проверки исходной provenance гипотезы по инвариантам восстановления, без субагентов.

## Контекст

Существующий `App::capture` может вернуть ошибку после создания canonical source, потому что local analysis и derived state выполняются позднее. Отдельный receipt после capture не закрывает crash window; SQLite-only/in-memory receipt не переживает canonical index rebuild. У strict Material v1 reader новые поля недопустимы. Требуется не более одного логического Material на scoped K после restart/rebuild, edits, soft delete и retries.

## Решение и основания

Выбран B: canonical journal reserving storage-generated Material ID до source publication. `PREPARED` фиксирует K, original versioned semantic digest, approved initial source hash и ID; `COMMITTED` завершает приём. Durable chained log/head сохраняют evidence независимо от editable Material body. SQLite receipt — projection, не источник истины.

Порядок: explicit acceptance → lock/recovery/lookup → durable PREPARED+head → create-only source+sync barriers → durable COMMITTED+head → SQLite → saved acknowledgement. Analysis не является частью успешности acceptance. Missing/ambiguous source остаётся `recovery_required`; повтор не создаёт новый ID и не resurrect deleted content.

Причина выбора — независимость transfer history от удаления optional origin полей/изменения Markdown и сохранение Material v1 schema. Это дороже co-publication provenance, но выполняет инварианты binding-before-publication, no-rebinding и history-survives-edits. Источник истины разделён по ответственности: canonical journal для immutable transfer history, Markdown для mutable Material content; journal не хранит вторую editable копию body.

## Альтернативы

**A: immutable transferOrigin в source header.** При сохранённом origin даёт простое co-publication и rebuild. Однако новый header ломает strict v1 reader. Clean removal origin из valid document без surviving witness не отличается от обычного legacy Material. Чтобы предотвращать это, нужно дополнительное evidence либо жёстко изменить source classification/format, уменьшая преимущество A. A разумен при запрете external edits и новой required schema, но для текущих условий B предпочтительнее.

**Receipt только в SQLite / после обычного capture.** Отклонён: canonical rename и DB commit не объединены в transaction. Lost receipt + новый UUID создают дубль.

**Deterministic Material ID из K без journal.** Недостаточен: не сохраняет immutable initial digest после body edit, не различает missing/deleted data, не решает version/lifecycle history. ID из K+digest ошибочно создавал бы два ID для конфликтующего payload.

## Доказуемые гарантии

- При сохранном journal/head, supported storage barriers и exclusive writer ownership K никогда не получает второй Material ID.
- Same K/digest после source publication возвращает тот же ID либо recovery error; changed digest конфликтует. Recovery не перезаписывает изменённый PREPARED source.
- SQLite rebuild не уничтожает authoritative acceptance history; Notes edits, soft delete и device revoke не удаляют binding.
- После supported restore новый generation отклоняет old-generation retries. Глобальное exactly-once между dataset generations не обещается.

Ни user acceptance, ни volatile received ACK не означают durable save. At-least-once retries не гарантируют доставку; saved ACK может потеряться. Process-crash simulation не доказывает power-loss durability.

## Совместимость, последствия и rollout

Material format остаётся v1. Предлагается explicit Nearby opt-in Vault format 2/capability, который new reader понимает, а old reader отклоняет до writes/repair. Нельзя просто добавить journal directory в v1 Vault: old backup исключит его и old reader не знает инвариантов. No mass Material rewrite; version/upgrade/restore protocol обязан быть отдельно реализован и проверен.

Стоимость: новый typed `capture_transfer` app/repository contract; fixed-ID create-only storage operation; журнал/head recovery/validation; projection uniqueness; version gate; backup/restore/doctor coverage; retention и Windows durability checks. Receiver остаётся выключенным до готовности этих частей.

Partial log loss обнаруживается chain/head, missing bound source останавливает приём. Полная согласованная потеря/rollback всех evidence может быть неотличима от никогда не существовавших transfers. Поэтому retention assumptions и generation-after-supported-restore обязательны. Hard purge/compaction/key rotation не входят в MVP без отдельного lifecycle protocol.

## Проверка и остающиеся вопросы

Synthetic filesystem model реализует B и reference-A stripping counterexample: [experiment](../../experiments/nearby-pairing-poc/README.md). Child-process termination и SQLite removal проверяют state transitions. Production Rust integration, actual backup/doctor upgrade, source no-clobber primitive, Windows native APIs и физический power loss — NOT VERIFIED.

Первый contract/digest implementation PR можно начинать. Это не разрешение включить production receiver или выдавать power-loss persistence за доказанную. До storage enablement нужен implementation review versioned canonical set и native durability evidence.
