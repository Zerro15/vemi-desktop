# Vemi cross-repository architecture audit (2026-10-02)

Статус: audit основан на текущих `main` четырёх сервисных репозиториев и GitHub Project. При аудите ADR были **предложениями для согласования**; принятие sync ADR отмечено ниже, они не меняют продуктовую архитектуру автоматически. Целевые принципы Material-first/local-first/opt-in взяты из утверждённых командных инструкций.

## Фактическая карта

```text
Web browser: Next.js 15 / React 19 / TypeScript
    └── same-origin /api proxy ──> FastAPI backend ──> PostgreSQL + файловое хранилище
                                                └── HTTP ──> vemi-ai (FastAPI, stateless)

Desktop: React / TypeScript ── Tauri 2 IPC ──> Rust core ──> Markdown vault + SQLite index + local originals
    └── currently no cloud sync adapter; cloud AI adapter unsupported
```

- **Backend** — владелец облачных аккаунтов, ownership, Material API, ingestion, taxonomy и semantic-search orchestration. SQLAlchemy разделяет Material, analysis, corrections, taxonomy и versioned embeddings. Оригиналы лежат во внешнем файловом storage с opaque `file_ref`.
- **AI** — stateless HTTP service с анализом, embeddings и model status. Не хранит пользователей или Materials; подключается к backend. Реально поддерживаются только mock adapters; документы прямо говорят, что они не годятся для production semantic quality.
- **Web** — cloud-first клиент backend. `/api/*` идёт через same-origin Next.js proxy; браузер не вызывает AI и хранит сессию в Secure/HttpOnly cookie. Frontend `Material` вручную повторяет backend response schema.
- **Desktop** — local-first. Rust core владеет Material и файловыми границами; Markdown — канонический local snapshot, SQLite — производный индекс/FTS/операционное состояние, binary originals — обычные локальные файлы. UI DTO генерируется из Rust-контракта. Сетевых sync/AI adapters сейчас нет.

## Межслойная модель Material

| Слой | Форма/владение | Lifecycle и privacy |
|---|---|---|
| Web | `text/link/document/image`, `title/content/source_url`, server `status`, `analysis`, confirmed `memory`; тип вручную повторяет backend | Cloud-owned, `user_id`; cloud API не представляет local-only, revision/CAS, tombstone или явный consent |
| Backend | Pydantic API schema + SQL rows для Material/Analysis/Correction/Taxonomy/Embedding | UUID4-строки, ownership-filtered; update без optimistic revision; DELETE физический и каскадный |
| AI | Analyze request `{item_id,type,content}` и отдельные result DTO; embed/model DTO | Stateless; AI `type` включает `message`, которого нет в backend MaterialType |
| Desktop | Rust domain Material: `text/url/pdf/image/file`, metadata/body, analysis, confirmed memory/actions | UUIDv7/revision, CAS, soft-delete tombstone, local original, независимые `syncAllowed` и `cloudAiAllowed` по умолчанию false |

Нет общей версионированной transport-модели/генерации/совместимости. Web↔backend работает как единый текущий server contract; прямой перенос между Web/Cloud/Desktop не определён.

## Подтверждённые расхождения и архитектурный долг

1. **Sync contract отсутствует.** Идентификаторы, типы, поля, revision, удаление, consent и подтверждённые действия несовместимы между desktop и cloud. Это настоящий pre-sync gate, не текущий runtime дефект. [Desktop #12](https://github.com/Zerro15/vemi-desktop/issues/12).
2. **Desktop reindex может молча убрать snapshot.** `Vault::refresh` индексирует найденные каталоги, затем удаляет SQL rows и перестраивает их. Если исчезла целая директория Material, копия body в SQLite тоже стирается; существующий тест проверяет только пропажу `source.md` внутри оставшейся директории. [Desktop #11](https://github.com/Zerro15/vemi-desktop/issues/11).
3. **Web теряет черновик при отказе сохранения.** UI очищает форму после обработчика, который поглотил API ошибку. [Frontend #28](https://github.com/Zerro15/vemi-frontend/issues/28).
4. **Image без OCR нельзя завершить в Memory из Web.** Для `not_supported` нет действия ручного подтверждения. [Frontend #29](https://github.com/Zerro15/vemi-frontend/issues/29).
5. **URL/PDF могут сохраняться, но не анализироваться.** Ingestion допускает 1M chars; AI analyze schema ограничивает content 50K; backend отправляет цельный материал и переводит анализ в `error`. [Backend #48](https://github.com/Zerro15/vemi-backend/issues/48).
6. **Cloud DELETE может оставить файл-сироту и всё равно вернуть 204.** DB row/cascade удаляются до file unlink; storage errors проглатываются. [Backend #49](https://github.com/Zerro15/vemi-backend/issues/49).
7. **Cloud и Desktop имеют разные правила reanalysis.** В Cloud повторный анализ меняет status на `needs_review`; semantic search отбирает только confirmed и удаляет embeddings. Desktop сохраняет подтверждённые Memory/actions при повторном анализе. Нужно решить, означает ли переанализ отозванное подтверждение, до общего контракта.
8. **Contract types дублируются.** Frontend вручную зеркалит backend DTO; backend повторяет AI Analysis result; AI допускает дополнительный `message` type; response `item_id` не сверяется backend-клиентом. Drift пока частично тестами не ловится.
9. **Desktop refresh — полная синхронная перепроверка всего vault на обычных операциях.** Это уже задокументированное ограничение foundation; стоимость растёт с размером и бинарными оригиналами.
10. **SQLite snapshot содержит полный сериализованный Material, включая body/confirmed content.** SQLite восстанавливаем из Markdown, но это вторая локальная копия чувствительного текста, а не только metadata. Её нельзя считать безопасным/пустым кэшем при backup/export.
11. **AI endpoints не имеют собственной auth.** Безопасность зависит от backend-private network boundary; доступность внешним клиентам без deploy проверки не подтверждена. До Beta проверить фактическое сетевое правило.
12. **Нет production AI adapter.** Это честно задокументировано и уже отслеживается [AI #16](https://github.com/Zerro15/vemi-ai/issues/16); mock embedding не доказывает semantic quality.

## Top 10 архитектурных рисков

1. Неопределённое consent/ownership/revision/tombstone отображение может отправить local-only данные в Cloud при появлении sync.
2. Несовпадение Material shapes и identifiers создаст silent loss при двустороннем обмене.
3. Разная reanalysis/confirmation семантика может скрывать подтверждённые Materials из поиска или менять пользовательские данные.
4. Сбой полного удаления local Material directory стирает SQLite snapshot без явного восстановления.
5. Большой импорт URL/PDF не проходит AI лимит и остаётся в error state.
6. Cloud hard-delete и подавленный storage failure оставляют оригиналы без владельца/retention trail.
7. Full vault refresh на каждом доступе даст плохую latency и write amplification по мере роста.
8. SQLite хранит дополнительную копию всего текста; backup, retention и encryption model пока не описаны как единая политика.
9. Mock-only AI не может поддержать обещание качественного семантического поиска; реальная модель требует измерений, limits и runtime policy.
10. Ручные дубли API-схем между сервисами позволяют незаметный contract drift.

## Top 10 сильных сторон

1. Чёткая разделённость Cloud FastAPI/PostgreSQL и Desktop Rust/Tauri; PostgreSQL не открыт Desktop напрямую.
2. Desktop исходно offline/local-first, без скрытых сетевых adapters и credentials.
3. Consent flags для sync и cloud AI раздельны и выключены по умолчанию.
4. Markdown имеет понятную роль канонического local snapshot; SQLite перестраиваем.
5. В Desktop есть revision/CAS и tombstone фундамент для корректной синхронизации.
6. Ownership проверяется в cloud API/repository; есть тесты межпользовательской изоляции.
7. Web использует same-origin proxy и HttpOnly cookie; браузер не ходит прямо в AI.
8. AI отделён как stateless service с adapter API, readiness и явными model/version/dimensions.
9. Модельные пакеты валидируются как данные, не исполняемый код; есть ограничения путей и проверка векторов.
10. Внутренний Desktop Material отделяет предложенный Analysis от явно подтверждённых Memory/actions; UI TS DTO генерируется из Rust.

## До sync

- Закрыть/согласовать Desktop #12: versioned transport DTO + явные Cloud/Desktop/Web adapters; не пытаться объединить внутренние SQLite и PostgreSQL модели.
- Решить стабильную identity/ownership схему, revision/etag и конфликтную политику, идемпотентность и порядок операций.
- Определить opt-in/отзыв разрешения, local-only enforcement на каждой отправке, действия при offline/partial failure.
- Зафиксировать tombstone, hard delete, retention, очистку оригиналов и восстановление; не терять удалённые изменения при синке.
- Согласовать reanalysis ↔ confirmation ↔ semantic retrieval, и Material ↔ derived Task/Event/Note.
- Добавить contract compatibility и privacy boundary checks, прежде чем добавлять network adapter.

## До public Beta

- Исправить #48 и #49; определить пользовательское восстановление/ошибки для upload/import/delete.
- Исправить #11, чтобы local reindex не удалял последний доступный snapshot молча.
- Устранить подтверждённые Web потери/невозможность завершения #28/#29.
- Проверить фактическую сетевую изоляцию AI API в deployment, потому что сервис не имеет своей auth.
- Если позиционирование обещает semantic AI/search — поставить реальный adapter, оценки качества/latency/resource budgets и честный fallback. #16 уже отслеживает production embeddings.
- Измерить refresh, FTS и API/search latency на ожидаемом бета-наборе; выбрать миграции/backup/retention процедуры.

## Можно отложить после v1 при явном scope

- ANN/vector index tuning — пока точный cosine search может быть достаточен для малого корпуса; решить по benchmark.
- Плагины/пользовательские расширения и третьесторонние integrations.
- Полностью общие экраны Web/Desktop и pixel-perfect mobile UI; сначала общий domain/wire boundary.
- Mobile native shell, пока не стабилизированы Material identity/sync/auth и capabilities.
- Connector execution для Calendar/Tasks и расширенная event/action automation.
- Большие корпусные оптимизации, если telemetry/benchmark подтверждают текущий размерный диапазон.

## Источники

Исследованы актуальные checked-out `main` кода/schema/migrations/tests/docs всех четырёх репозиториев, root PROJECT_STATE, командные правила, открытые GitHub Issues/PR и Vemi Roadmap. Актуальные commit ids указаны в финальном отчёте. Тесты не запускались: это статический audit, пользователь просил изучить тесты, а не выполнять suite.

## ADR

Статус первоначального аудита: Proposed. Позднее принят ADR-0005 и добавлены Accepted ADR-0009–0015; остальные требуют принятия до реализации:

- [ADR-0001 Local-first](adr/0001-local-first.md)
- [ADR-0002 Material model](adr/0002-material-model.md)
- [ADR-0003 Desktop ↔ Cloud boundary](adr/0003-desktop-cloud-boundary.md)
- [ADR-0004 AI boundary](adr/0004-ai-boundary.md)
- [ADR-0005 Sync boundary](adr/0005-sync-boundary.md)
- [ADR-0006 Shared Web/Desktop UI/API](adr/0006-web-desktop-shared-ui-api.md)
- [ADR-0007 Plugin/extension boundary](adr/0007-plugin-extension-boundary.md)
- [ADR-0008 Mobile reuse](adr/0008-mobile-reuse.md)
## Решения после аудита —2026-10-03
По отдельному поручению приняты ADR-0005 и ADR-0009–0015 (sync defaults). Остальные ADR-0001–0004/0006–0008 остаются Proposed. См. [production defaults](../sync-production-defaults.md) и [readiness](../sync-production-readiness.md). Это не реализация sync.
