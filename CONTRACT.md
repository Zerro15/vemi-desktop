# Контракт Rust ↔ UI

Документ для фронтенда (React + TypeScript). Описывает, **что** и **в каком виде**
UI получает от ядра. Логика — только в Rust; UI показывает данные, принимает ввод
и показывает ошибки.

## Правила провода

- Поля — **camelCase**.
- Даты — `"YYYY-MM-DD"`; моменты — ISO-8601 с таймзоной (`"2026-09-29T15:00:00+05:00"`).
- Идентификаторы — строки.
- Перечисления — строковые литералы (`"task" | "event" | "note"`).
- Ошибки — `CommandError { code, message }`, `code` — строковый литерал.

## Типы

Генерируются из Rust (specta) в **`bindings/types.ts`**:

```powershell
cargo run -p brain-contract --example export-bindings
```

Сейчас — только типы. В M4 команды и события подключаются через `tauri-specta`,
и биндинг станет полным (типизированный клиент `commands.*`, `events.*`).

## Команды (план: реализуются в M4)

| Команда | Аргументы | Возврат |
|---|---|---|
| `extractPreview` | `text: string` | `CandidateDto[]` |
| `ingest` | `text: string` | `QueueItemDto[]` |
| `queueList` | — | `QueueItemDto[]` |
| `queueGet` | `id: string` | `QueueItemDto \| null` |
| `approve` | `id: string, chosen?: string` | `ApproveResultDto` |
| `reject` | `id: string` | `void` |
| `edit` | `id: string, patch: CandidatePatchDto` | `void` |
| `auditList` | `limit?: number` | `AuditEntryDto[]` |
| `status` | — | `StatusDto` |
| `settingsGet` / `settingsSet` | — / `SettingsDto` | `SettingsDto` |

`ApproveResultDto = { outcome: "task" | "event" | "rejected" | "edited"; id: string | null }`
`CandidatePatchDto = { title?: string; due?: string; start?: string; end?: string }`

Все команды могут завершиться ошибкой `CommandError`.

## События (план: M4)

| Событие | Payload | Когда |
|---|---|---|
| `queue:changed` | `{ pending: number }` | очередь изменилась |
| `sync:progress` | `{ done: number; total: number }` | идёт внешний синк |
| `log` | `{ level: "info" \| "warn" \| "error"; message: string }` | для экрана диагностики |
| `error` | `CommandError` | фоновая ошибка |

## Примеры JSON

`CandidateDto`:
```json
{
  "id": "01a0e7bd-079e-70de-823f-d27a963c3341",
  "kind": "event",
  "title": "Встреча в восемь",
  "due": null,
  "start": "2026-09-28T20:00:00+05:00",
  "end": null,
  "period": null,
  "confidence": 0.9,
  "alternatives": ["2026-09-29T08:00:00+05:00"],
  "evidence": "встреча в восемь"
}
```

`QueueItemDto`:
```json
{
  "id": "01a0e7bd-079e-70de-823f-d27a963c3341",
  "candidate": { "...": "CandidateDto" },
  "state": "pending",
  "decidedAt": null,
  "note": null
}
```

`CommandError`:
```json
{ "code": "invalid", "message": "неверный ввод: у события нет времени" }
```

## Коды ошибок

`not_found` · `invalid` · `storage` · `inference` · `external` · `internal`

## Семантика, важная для UI

- **`approve` события без времени** упадёт с `invalid`. Если у кандидата есть
  `alternatives` — покажи выбор и передай выбранное в `chosen`.
- **`approve` заметки** (kind `note`) упадёт с `invalid`: заметки появятся вместе
  с markdown-хранилищем. Пока — только `reject`/`edit`.
- **Повторное решение** по одному пункту (`approve` дважды) — ошибка `invalid`.
- **Нет сигнала → нет кандидата:** фразы без явной задачи/события не создают пунктов.

## Версионирование

Контракт версионируется вместе с приложением. При несовместимом изменении — обновляем
`bindings/types.ts` и этот документ одним изменением. UI не должен зависеть от полей,
которых нет в `bindings/types.ts`.
