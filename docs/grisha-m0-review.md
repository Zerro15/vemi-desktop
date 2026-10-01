# Техническая карта сохранённого M0

Это карта источника, не оценка человека и не принятие готовой архитектуры.
Источник: `vemi-frontend/rust-core`, сохранённый в `vemi-desktop/import/grisha-m0`.
HEAD: `065cee9fa0a898eef5a5d32a344386d9ba3ddf07`.
Tree: `e0e10a44b20c553037f70b661f7dc8de8c6b6a4f`.
Один root commit, 65 tracked файлов; commit/tree и все file entries совпали 1:1.
Original Author сохранён: `rybin <overg2413@gmail.com>`; GitHub identity `nedjik` подтверждена Богданом.
Пути ниже относятся к import branch, а не к документационному main.

## Reusable foundations

| Часть | Источник | Что можно использовать после согласования |
| --- | --- | --- |
| Ports/adapters и use cases | `rust/crates/brain-core/src/ports.rs`, `brain-app/src/ingest.rs`, `brain-app/src/review.rs`, `brain-runtime/src/lib.rs` | Разделение domain, сценариев и I/O; конкретные порты сейчас ориентированы на candidate extraction |
| SQLite и migrations | `brain-adapters/src/storage.rs`, `brain-adapters/migrations/0001_init.sql`, `brain-adapters/migrations/0002_schema_v1.sql` | WAL, последовательные миграции, raw/queue, FTS5, audit/outbox/sync state; schema требует Material-first решения |
| UUID, revision, tombstones | `brain-core/src/id.rs`, `brain-adapters/src/repo/task.rs` | UUID v7, revision/updated_at/deleted_at, мягкое удаление; это задел, а не готовый sync/conflict protocol |
| Audit и unit-of-work | `brain-core/src/ports.rs`, `brain-adapters/src/repo/audit.rs`, `brain-adapters/src/db.rs` | Атомарные изменения ingest/review и записи аудита; согласовать события Material |
| Rust ↔ TS contract | `brain-contract/src/dto.rs`, `brain-contract/examples/export-bindings.rs`, `bindings/types.ts`, `CONTRACT.md` | DTO и Specta export; текущие типы не являются готовым Tauri bridge |
| Tests и CLI | `brain-core/tests/`, `brain-app/tests/usecases.rs`, `brain-adapters/src/repo/tests.rs`, `brain-cli/src/main.rs`, `rust/README.md` | Corpus/snapshot/repository/usecase/DTO проверки и `brain-dev` для ручной локальной разработки |

Все короткие crate paths в таблице имеют префикс `rust/crates/`.
Статически найдены **69 объявлений** `#[test]`/`#[tokio::test]`. Тесты здесь не запускались;
это не подтверждение успешного CI, UI integration или измеренного AI качества.

## Требует адаптации к Vemi

- `CandidateKind::{Task, Event, Note}` в `brain-core/src/model.rs`, raw → extraction →
  queue → approve в `brain-app/src/review.rs` описывают другой центр domain.
  `RawItem` — ingest record, не автоматически Material. Сначала согласовать Material,
  metadata/file reference/policies и derived entities в design Issue.
- SQLite notes как Markdown/files и производный index требуют явного соответствия
  Material storage; не копировать schema как готовую модель Vemi.
- Telegram-first flow, Google Calendar/Tasks, relay, обязательная local LLM,
  `brain` naming и документы «Второй мозг» требуют отдельного решения.
  Часть интеграций пока представлена только планами/stubs, не готовыми адаптерами.
- `rust/apps/desktop` и `rust/apps/relay` — stubs; типы TS не равны готовым UI/native commands.

## Пока заморозить

Telegram, relay, Calendar/Tasks, voice, advanced agents и integrations не входят
в ближайший core MVP. Все исходные файлы/планы остаются в import без удаления.

## Перед переносом в main

Получить ответ Гриши по Material-first границам, UUID/version/timestamps/tombstones,
storage/sync/cloud AI permissions и mapping raw/candidate/task/event/note. Согласовать
пять небольших этапов переноса, автора каждого PR, provenance и реальные проверки.
Не рефакторить import; сохранять authorship при подготовке новой main history.

Статическая проверка tracked tree не выявила credential/private-key файлов и известных
форматов токенов. Это ограниченная проверка источника, не полный security audit.
