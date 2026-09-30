# M0 — Отчёт о завершении этапа «Ядро на Rust»

> **Статус: M0 выполнен полностью (задачи M0-0 … M0-15).**
> Дата: 30 сентября 2026. Основание: `TASKS.md`, `ARCHITECTURE.md`, `STACK.md`, `CONTRACT.md`.

## 1. Что доказывал этап

Что на Rust можно собрать **работающее ядро** «второго мозга» без I/O-долгов: из сырого
русского текста получать кандидата (задача/событие) с корректным сроком, безопасно
(транзакционно) вести очередь «Разбор», и делать это проверяемо (тесты + корпус + snapshot).

Результат: ядро готово, проверено, и на него уже опираются CLI и контракт для UI.

## 2. Что сделано (по задачам)

| Задача | Итог |
|---|---|
| M0-0 Каркас workspace | Cargo-workspace, крейты, clippy/fmt, CI-команды |
| M0-1 Типы-основания | `Id` (UUID v7), `DomainError`, `Result` |
| M0-2 Доменная модель | `RawItem`, `Candidate`, `QueueItem`, `Task`, `Event`, `Note`, `AuditEntry`, … |
| M0-3 Порты | `Source`, `ExtractionEngine`, `Inference`, `Transcriber`, `CalendarSink`, `TaskSink`, `Repository`, `Secrets`, `Clock`, `Notifier`, `Queue`, `AuditLog`, `UnitOfWork` + тестовые двойники |
| M0-4 Парсер русского времени | абсолютные и абстрактные даты, время текстом, дисамбигуация AM/PM, варианты при неоднозначности |
| M0-5 Правила извлечения | задача vs событие, дедлайн, диапазоны (выходные), заголовок |
| M0-6 Каскад | правила первыми, LLM — только при неуверенности (пока `NoopInference`) |
| M0-7 SQLite + миграции | `rusqlite` (bundled) + `rusqlite_migration`, WAL |
| M0-8 Схема v1 | 10 таблиц, soft-delete/tombstones, FTS5-индекс заметок |
| M0-9 Репозитории | доступ по именам колонок, мягкое удаление, очередь |
| M0-10 `ingest` | извлечение до транзакции + атомарная запись |
| M0-11 `review` | approve/reject/edit, выбор времени, дефолт конца события |
| M0-12 Журнал | `audit_log` на все шаги и решения |
| M0-13 CLI `brain-dev` | extract / ingest / queue / audit, флаги, `--at` |
| M0-14 Качество и наблюдаемость | корпус фраз + snapshot, `tracing` в stderr/файл, `deny(missing_docs)` |
| M0-15 Документация | `rust/README.md`, `CONTRACT.md`, обновлённые корневые документы |

## 3. Архитектура

```
Telegram (M1) ─┐
hotkey / файл ─┴─▶ Source ─▶ извлечение (правила → LLM) ─▶ очередь «Разбор»
                                                              │ approve/reject/edit
                                                              ▼
                                            tasks / events  + audit_log
```

**Слои и крейты:**

| Крейт | Роль | Зависит от |
|---|---|---|
| `brain-core` | домен, порты, разбор дат, правила, каскад (без I/O) | — |
| `brain-adapters` | SQLite (миграции, репозитории), журнал | `brain-core` |
| `brain-app` | use-cases `ingest`, `review` | `brain-core` |
| `brain-runtime` | composition root: собирает всё в `Runtime` | core + adapters |
| `brain-contract` | DTO/ошибки для UI + генерация TS-типов | `brain-core` |
| `brain-cli` | бинарник `brain-dev` | core + app + runtime |
| `apps/desktop`, `apps/relay` | заглушки (M4 и M1) | — |

Принцип соблюдён: **домен не знает про I/O**, всё внешнее — через порты.

## 4. Ключевые решения

- **Логика только в Rust.** CLI и будущий UI — тонкие клиенты; логика переиспользуется через use-cases.
- **Заметки — `.md`-файлы (источник правды); БД — производный индекс.** В схеме нет таблицы с содержимым заметок: только `note_index` + `note_fts`.
- **Транзакции.** Порт `UnitOfWork`; SQLite за реентрантным мьютексом; вложенные транзакции → `SAVEPOINT`.
- **Precision-first.** Нет явного сигнала — нет кандидата («просто дата» уходит в LLM-каскад).
- **Не выдумывать данные.** Незаданный конец события не подставляется в извлечении (дефолт +1 ч — только при записи в календарь).
- **Типы для UI генерируются** (specta → `bindings/types.ts`); провод — camelCase + ISO-строки; в M4 подключится `tauri-specta`.
- **`confidence: f64`**, `Id` — UUID v7, время — unix-секунды, даты — `YYYY-MM-DD`.

## 5. Хранилище

- Миграции: `0001_init` (каркас), `0002_schema_v1`. Правило: только добавляем; правка на месте — лишь до первого релиза.
- Таблицы: `raw_items`, `candidates` (=очередь, поле `state`), `tasks`, `events`, `chats`, `audit_log`, `outbox`, `sync_state`, `settings`, `note_index`.
- Задел: `revision`/`updated_at`/`deleted_at` (путь к будущему E2E-синку).
- FK: `candidates.raw_item_id → raw_items(id)` (`ON DELETE CASCADE`).

## 6. Тестирование и качество

```
cargo test  → 69 passed
  brain-core unit 43 · corpus 1 · snapshot 1
  brain-adapters 15 · brain-app 7 · brain-contract 2
cargo clippy --workspace --all-targets -D warnings → чисто
cargo fmt --all -- --check → чисто
```

- **Корпус** `crates/brain-core/tests/data/phrases.txt` (18 фраз) — проверка правил на реальных формулировках. Корпус поймал реальный дефект точности («хорошая погода сегодня» → задача), исправлено.
- **Snapshot** `crates/brain-core/tests/data/extraction.snapshot.json` — стабильная проекция извлечения; регенерация `UPDATE_SNAPSHOTS=1`.
- Все ревью-замечания (1–22) закрыты; коррекции закреплены тестами.

## 7. Как запускать

```powershell
cd rust
cargo test
cargo clippy --workspace --all-targets -- -D warnings

# CLI
cargo run -p brain-cli --bin brain-dev -- extract "созвон завтра в 15:00"
cargo run -p brain-cli --bin brain-dev -- ingest  "скинь отчёт до пятницы"
cargo run -p brain-cli --bin brain-dev -- queue list
cargo run -p brain-cli --bin brain-dev -- queue approve <id> [--at "2026-09-29 08:00"]

# TS-типы контракта
cargo run -p brain-contract --example export-bindings   # → ../bindings/types.ts
```

## 8. Контракт с UI

`CONTRACT.md` + `bindings/types.ts` (сгенерированы). Формат: camelCase, ISO-строки,
энумы-литералы, `CommandError { code, message }`. Команды и события Tauri добавятся
в M4 (`tauri-specta`). Фронтенд может стартовать на мок-данных уже сейчас.

## 9. Отклонения и дополнения к плану M0

- Добавлены крейты **`brain-runtime`** и **`brain-contract`** (не были в исходном списке M0; понадобились для единой сборки и контракта с UI).
- `ExtractionEngine` сделали **async** (каскад может звать модель) — это изменение порта.
- `QueueItem.id` убран в пользу `QueueItem::id()` (== id кандидата).
- Tombstones реализованы как **мягкое удаление** задач/событий.
- `confidence` изменён `f32 → f64`.

## 10. Известные ограничения / техдолг

- **LLM ещё заглушка** (`NoopInference`): каскад работает, но настоящая модель (`llama.cpp`) — задача Фазы 1 (M1+).
- **Заметки не пишутся**: `.md`-хранилище и индексатор — позже (Фаза 3); approve заметки сознательно даёт ошибку.
- **Парсер:** одно выражение времени на фразу; словарь ограничен (нет «по средам», «через полтора часа»).
- **CLI:** флаги только перед командой; `queue list` показывает лишь `pending`.
- **Мелкое:** specta выводит `confidence: number | null` (шире реального).
- Реальный релей/бот, Google-коннектор, десктоп-UI — вне M0.

## 11. Артефакты

- Документы: `CONCEPT.md`, `ARCHITECTURE.md`, `V1-PLAN.md`, `TASKS.md`, `ROADMAP.md`, `STACK.md`, `CONTRACT.md`, `M0-REPORT.md`, `rust/README.md`.
- Код: `rust/crates/{brain-core,brain-adapters,brain-app,brain-runtime,brain-contract,brain-cli}`, `rust/apps/{desktop,relay}`.
- Данные тестов: `rust/crates/brain-core/tests/data/{phrases.txt,extraction.snapshot.json}`.
- Миграции: `rust/crates/brain-adapters/migrations/{0001_init.sql,0002_schema_v1.sql}`.
- Типы для UI: `bindings/types.ts`.

## 12. Готовность к M1

Ядро, хранилище, очередь, журнал, CLI и контракт готовы. Для M1 (релей + общий Telegram-бот)
есть всё необходимое: `Source` как порт, `brain-runtime` для сборки, формат сырья (`RawItem`),
очередь и журнал. Десктоп-UI (M4) уже опирается на готовый контракт.
