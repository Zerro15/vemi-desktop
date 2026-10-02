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
