# brain (Rust) — ядро и отладочный CLI

Продукт «Второй мозг» на Rust: домен, порты, SQLite-хранилище и use-cases.
Общая документация — в корне репозитория (`../CONCEPT.md`, `../ARCHITECTURE.md`, …).

## Крейты

| Крейт | Что внутри | Зависит от |
|---|---|---|
| `brain-core` | домен, порты (traits), разбор русских дат, правила извлечения, каскад | — (без I/O) |
| `brain-adapters` | SQLite (миграции, репозитории), журнал | `brain-core` |
| `brain-app` | use-cases: `ingest`, `review` (approve/reject/edit) | `brain-core` |
| `brain-runtime` | composition root: собирает адаптеры и use-cases в `Runtime` | core + adapters |
| `brain-contract` | DTO и ошибки для UI + генерация TS-типов (specta) | `brain-core` |
| `brain-cli` | бинарник `brain-dev` | core + app + runtime |
| `apps/desktop` | Tauri: `src-tauri` (Rust) + `src` (React/TS) — этап M4 | — |
| `apps/relay` | заглушка релея — этап M1 | — |

Принцип: **домен не знает про I/O**; всё внешнее подключается через порты
(`brain_core::ports`). Use-cases собираются в composition root — `brain-cli`.

## Сборка и проверки

```powershell
cd rust
cargo build
cargo test                 # 67 тестов: core + corpus + snapshot + adapters + app
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Snapshot извлечения (`brain-core`): при намеренном изменении правил перегенерируй
эталон и просмотри дифф:

```powershell
$env:UPDATE_SNAPSHOTS="1"; cargo test -p brain-core --test snapshot; Remove-Item Env:\UPDATE_SNAPSHOTS
```

## `brain-dev` — отладочный CLI

База по умолчанию — `brain-dev.db` (рядом). Флаги задаются **перед** командой.

```powershell
cargo run -p brain-cli --bin brain-dev -- extract "созвон завтра в 15:00"
cargo run -p brain-cli --bin brain-dev -- ingest  "скинь отчёт до пятницы"
cargo run -p brain-cli --bin brain-dev -- queue list
cargo run -p brain-cli --bin brain-dev -- queue approve <id> [--at "2026-09-29 08:00"]
cargo run -p brain-cli --bin brain-dev -- queue reject  <id>
cargo run -p brain-cli --bin brain-dev -- audit
```

Флаги: `--db <path>`, `--json`, `--at <когда>`, `--log-file <path>`; текст можно
подать из файла через `--file <path>`.

Логи: по умолчанию в **stderr**, либо в файл при `--log-file`. Уровень — `RUST_LOG`
(по умолчанию `info`):

```powershell
$env:RUST_LOG="debug"
cargo run -p brain-cli --bin brain-dev -- --log-file brain-dev.log ingest "позвони маме"
```

## Контракт с UI

DTO и ошибки для фронтенда — в `brain-contract`. TS-типы генерируются:

```powershell
cargo run -p brain-contract --example export-bindings
```

Пишет `<корень репозитория>/bindings/types.ts`. Описание команд, событий и форматов —
в `../CONTRACT.md`. В M4 добавляется `tauri-specta` (команды и события целиком).

## Данные

- `notes/` — заметки (`*.md`) — **источник правды** (в этой фазе ещё не пишутся).
- `brain-dev.db` — SQLite-индекс и операционное состояние (очередь, задачи, события, журнал).
- Схема — миграции в `crates/brain-adapters/migrations/` (только добавляем).

## Что уже работает

- Разбор русских дат/времени (абстрактные даты, время текстом, дисамбигуация AM/PM,
  неоднозначность → варианты).
- Извлечение правилами: задача vs событие, дедлайн, диапазоны (выходные).
- Каскад: правила первыми, LLM — только при неуверенности (пока `NoopInference`).
- Очередь «Разбор» с транзакционными решениями (approve/reject/edit) и журналом.
- Корпус и snapshot-тесты извлечения.

## Что дальше

M1 — релей и Telegram-бот (см. `../TASKS.md`).
