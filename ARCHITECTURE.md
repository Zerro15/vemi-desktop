# Архитектура Фазы 1 (полностью десктопная)

> Полный Rust, Tauri, **один бинарник (десктоп) + минимальный релей в v1.** «Мозг»,
> хранение и подключения — на устройстве; релей только раздаёт апдейты общего бота.
> Цель документа: заложить основу так, чтобы Фазы 2–5 добавлялись **адаптерами**,
> не переписывая ядро.
> Основа: `CONCEPT.md`, `STACK.md`, `V1-PLAN.md`.

---

## 1. Telegram, общий бот и минимальный релей (v1)

Один токен бота может опрашивать **только один** потребитель апдейтов, поэтому **общий
бот на нескольких тестеров требует посредника**. В v1 это **минимальный релей**:

- релей держит токен **общего бота** и принимает апдейты (webhook или long polling);
- пользователь **не создаёт своего бота** — он **подключает** приложение к релею
  (pairing-код); Telegram-аккаунт и чаты привязываются к его клиенту;
- релей **пересылает** апдейт нужному клиенту по **WebSocket**; контент не хранит
  дольше TTL (только очередь для офлайн-клиента);
- клиент — единственный, кто обрабатывает, хранит и думает.

**Что релей НЕ делает:** не хранит переписку, не «думает», не ходит в Google, не держит
моделей. «Мозг» — всегда на устройстве.

**Цена и выгода:**

| Выгода | Цена |
|---|---|
| Пользователю не нужно создавать бота (онбординг проще) | Появилась серверная компонента (хостинг) |
| Работает, даже когда ПК выключен (очередь с TTL) | Релей видит контент транзитом → нужен дисклеймер |
| Один общий бот обслуживает всех тестеров | Нужны pairing и WS-соединение |

**Инвариант:** релей — **тупой пересыльщик**. Всё, что «думает», остаётся на клиенте,
поэтому релей не разрастается (см. §16).

---

## 2. Принципы архитектуры

1. **Гексагональная (ports & adapters).** Домен в центре; всё I/O — адаптеры.
2. **Порты как traits.** Источники, инференс, календари, хранилище — за traits.
   Новый источник/движок = **новый адаптер, ядро не трогаем**.
3. **Домен не знает** про Tauri, SQLite, Telegram, llama.cpp.
4. **Async только на границе** (tokio); домен — синхронный и чистый (легко тестировать).
5. **Все side-effects — через approval**, всё пишется в журнал.
6. **Reliability через outbox**, а не «в памяти»: ничего не теряется при падении.

---

## 3. Cargo workspace

```
rust/
  crates/
    brain-core       # домен: типы, порты (traits), чистая логика (даты, правила)
    brain-adapters   # SQLite, Telegram(via relay), Google, llama.cpp, whisper, keychain
    brain-app        # use-cases: ingest, review (approve/reject/edit)
    brain-runtime    # composition root: собирает адаптеры+use-cases в Runtime
    brain-contract   # DTO/ошибки для UI + генерация TS-типов (specta)
    brain-cli        # бинарник brain-dev (использует brain-runtime)
  apps/
    desktop/         # Tauri: src-tauri (Rust: commands) + src (React/TS)
    relay            # минимальный сервер: общий бот, раздача апдейтов по WS
```

**Раскладка репозитория:** `rust/` — код продукта; `python/` — выбрасываемый прототип
(поведенческая спецификация); документация — в корне.

Три крейта + приложение релея — достаточно, чтобы домен был чистым, и не больно на старте.

---

## 4. Порты (контракт ядра)

```rust
// brain-core::ports

pub trait Source {                        // приём сырья
    async fn next(&mut self) -> Result<RawItem>;
}

pub trait ExtractionEngine {              // сырьё → кандидаты
    fn extract(&self, item: &RawItem) -> Result<Vec<Candidate>>;
}

pub trait Inference {                     // LLM (llama.cpp; позже — другой движок)
    async fn complete(&self, req: InferenceRequest) -> Result<InferenceResponse>;
}

pub trait Transcriber {                   // STT (whisper-rs)
    async fn transcribe(&self, audio: &[u8]) -> Result<String>;
}

pub trait CalendarSink {                  // Google Calendar, .ics
    async fn upsert_event(&self, e: &Event) -> Result<ExternalRef>;
}

pub trait TaskSink {                      // Google Tasks
    async fn upsert_task(&self, t: &Task) -> Result<ExternalRef>;
}

pub trait Repository<T> { /* get/put/list/delete */ }

pub trait Secrets {                       // токены: keychain
    fn get(&self, key: &str) -> Result<Option<String>>;
    fn set(&self, key: &str, value: &str) -> Result<()>;
}

pub trait Clock { fn now(&self) -> DateTime<Local>; }   // для тестов

pub trait Notifier {                      // сводки, уведомления
    async fn notify(&self, msg: &Notification) -> Result<()>;
}
```

**Почему это главное.** Фаза 2 (файлы, VK, почта, Microsoft/Яндекс) — это новые
`Source` и `CalendarSink`. Фаза 4 (агент) — расширение use-cases. Меняется только
набор адаптеров.

---

## 5. Доменная модель

```rust
pub struct RawItem {
    pub id: Id,
    pub source: SourceKind,          // Telegram | Hotkey | File | Voice
    pub external_id: Option<String>,
    pub text: String,
    pub attachments: Vec<Attachment>,
    pub chat_ref: Option<ChatRef>,   // где поймано
    pub received_at: DateTime<Local>,
}

pub enum CandidateKind { Task, Event, Note }

pub struct Candidate {
    pub kind: CandidateKind,
    pub title: String,
    pub due: Option<NaiveDate>,      // задача: дедлайн
    pub start: Option<DateTime>,     // событие
    pub end: Option<DateTime>,
    pub confidence: f64,
    pub alternatives: Vec<DateTime<Local>>, // варианты при неоднозначности (08:00/20:00)
    pub evidence: String,            // цитата-основание
    pub source_item: Id,
}

pub enum QueueState { Pending, Approved, Rejected, Edited, Synced, Failed }

// id пункта очереди == id кандидата (см. QueueItem::id()).
pub struct QueueItem { pub candidate: Candidate, pub state: QueueState, pub decided_at: Option<DateTime> }
```

Задача = сделать + **дедлайн**. Событие = **поприсутствовать** (+ время). Разбор
разносит по разным приёмникам (Tasks / Calendar).

---

## 6. Пайплайн обработки

```
Source ─▶ RawItem ─▶ [нормализация] ─▶ ExtractionEngine ─▶ Candidate[]
   ─▶ Queue(Pending) ─▶ Review(approve/reject/edit) ─▶ Commit
        ─▶ TaskSink / CalendarSink ─▶ Synced
        └────────────────────▶ audit_log
```

- **Правила → LLM только для неоднозначного.** Дата/время по-русски — детерминированно;
  LLM вызывается, когда правила не уверены.
- **Precision-first:** в v1 всё идёт в очередь, автосоздания нет.
- **Неоднозначность не угадывается молча:** кандидат может нести варианты (напр.
  время 08:00 / 20:00), а «Разбор» даёт пользователю выбрать.
- **Dedup:** одинаковые кандидаты из потока схлопываются.

---

## 7. Воркеры (tokio) и event bus

- **Соединение с релеем (WebSocket)** — приём апдейтов, автопереподключение; фильтр по
  включённым чатам — на клиенте.
- **Sync worker** — очередь на отправку в Google, ретраи с backoff.
- **Scheduler** — утренняя (по умолчанию) и недельная сводки, локальное время.
- **Supervisor** — перезапуск воркеров, статус в UI.
- **Event bus** — `tokio::broadcast` для UI-обновлений + **outbox в БД** для надёжности.

---

## 8. Хранилище: файлы — правда, БД — индекс

**Инвариант:**
- **Заметки — это `.md`-файлы (`notes/`). Источник правды.** Совместимо с Obsidian.
- **SQLite — производный индекс** и операционное состояние, полностью пересобираемый
  из файлов (`reindex --rebuild`).

Что в БД:
- **индекс заметок:** `note_index` (путь, хеш содержимого, mtime) + `note_fts` (FTS5) —
  заполняется индексатором из файлов, источником правды не является;
- **операционные данные:** `raw_items`, `candidates` (очередь), `tasks`, `events`,
  `chats`, `audit_log`, `outbox`, `sync_state`, `settings`.

**Заложить сразу (дёшево, но критично для будущего):**

- **миграции** схемы с первого дня;
- **`revision` / `updated_at` + tombstones** → будущий E2E-синк (Фаза 5) без переделки;
- **FTS5** — под будущий поиск (Фаза 3).

Данные: app data dir; `notes/*.md` (совместимо с Obsidian); `models/`; `logs/`;
`config`; **секреты — в OS keychain.**

---

## 9. Локальный инференс

`llama-cpp-2` (GGUF), `whisper-rs` (STT), `fastembed-rs`/`ort` (эмбеддинги). Всё —
**в процессе**, без Ollama. Модели скачиваются при первом запуске с выбором размера.

---

## 10. Google без сервера

OAuth **installed-app**: loopback `127.0.0.1`, `yup-oauth2`; refresh token в keychain.
`Calendar` + `Tasks`; `.ics` — универсальный fallback.

---

## 11. Tauri-слой и контракт с UI

**Правило: UI — тонкий клиент; вся логика в Rust.** Иначе появятся две реализации
(CLI и UI), которые разъедутся.

- **`brain-runtime`** — общий composition root для CLI и десктопа (БД, репозитории,
  движок, часы). Логики в нём нет, только проводка.
- **`brain-contract`** — граница с UI: **DTO** и `CommandError`. UI не видит доменные
  типы; домен может меняться, не ломая фронт.
- **Провод:** `camelCase`, даты — `"YYYY-MM-DD"`, моменты — ISO-8601, id — строки,
  перечисления — строковые литералы.
- **Команды/события:** Tauri IPC (не HTTP). Команды — обёртки над use-cases; события
  (`queue:changed`, `sync:progress`, …) шлём в UI из фоновых воркеров.
- **Типы для фронта генерируются** (specta → `bindings/types.ts`); в M4 добавляется
  `tauri-specta` и биндинг покрывает команды и события целиком.
- **Трей + автозапуск** — чтобы приём апдейтов и синк работали в фоне.

**Фронтенд:** React + TypeScript. Полное описание контракта — см. `CONTRACT.md`.

---

## 12. Тестируемость

- **core** — без I/O: юнит-тесты на даты, извлечение, машину состояний очереди.
- **snapshot-корпус** русских фраз «→ задача/событие» — регрессия качества.
- **адаптеры** — интеграционные на temp-SQLite; Telegram/Google — через фейковые
  реализации traits.

---

## 13. Ошибки, логи, наблюдаемость

`thiserror` (домен) + `anyhow` (граница), `tracing` в файл, `audit_log` в БД,
экран диагностики в UI.

---

## 14. Что заложить сейчас ради будущего (дёшево, но важно)

1. Порты/адаптеры — источники, календари, инференс сменные.
2. Миграции БД + `revision`/tombstones — путь к E2E-синку.
3. Vault/`workspace_id` в модели — несколько хранилищ без боли.
4. Чистые use-cases — их потом вызовет и сервер (Фаза 5), не переписывая домен.
5. Строки — вынести (i18n-готовность).

**Не закладывать лишнее:** плагины, графы, облако «на всякий случай».

---

## 15. Принятые решения

- **UI:** React + TypeScript; типы Rust↔TS — `tauri-specta` (в M4), сейчас `specta` → `bindings/types.ts`.
- **Контракт с UI:** DTO в `brain-contract`; провод — camelCase + ISO-строки (см. `CONTRACT.md`).
- **Платформы (v1):** только Windows.
- **Модель:** v1 — обычный **GGUF 4B** (`llama.cpp`); **тернарные — после проверки
  качества** и поддержки движком. `Inference` — сменный порт.
- **Telegram в v1:** **общий бот + минимальный релей** (несколько тестеров). Логика
  извлечения живёт на клиенте; релей только пересылает.

---

## 16. Релей: v1 — минимальный, развитие — после MVP

В v1 релей нужен **только чтобы раздать апдейты общего бота** нескольким тестерам,
и обязан оставаться тупым:

- держит токен бота, принимает апдейты, пересылает клиенту по WS;
- не хранит контент дольше TTL, не «думает», в Google не ходит.

**После MVP** релей развивается в always-on приём (ПК выключен), мобильный синк и push —
но **инвариант тот же:** «мозг» на устройстве, релей — пересыльщик.

Что заложено уже сейчас, чтобы развитие не стоило переделки:

- **use-cases чистые** → их вызовет и сервер, не переписывая домен;
- **`Source` — trait** → транспорт (WS через релей) меняется без правки ядра;
- в схеме БД с первого дня — **`revision`/tombstones** → синхронизация не потребует миграции.

**Инвариант, который нельзя нарушать:** даже с релеем «мозг» остаётся на устройстве,
релей — тупой пересыльщик, контент у него не хранится дольше TTL.
