# Notes / Markdown Editor MVP — технический план

**Дата:** 2026-10-10
**Статус:** проектирование; реализацию и изменение формата данных этим документом не выполняем.

## 1. Выбранная архитектура

### Решение

Добавить в существующий экран Material режим редактирования Markdown. React держит быстрый локальный буфер, CodeMirror 6 отвечает за редактирование обычного текста, Rust остаётся единственной границей чтения и записи Vault. Markdown preview строится отдельно из буфера. Не создавать отдельную сущность Notes и не переносить note body в SQLite.

Поток данных:

```text
CodeMirror buffer
  ├─ local recovery draft (.vemi/recovery)
  └─ Rust editor API ─ CAS revision + source hash
       ├─ materials/<id>/source.md (canonical Material)
       └─ SQLite snapshot / FTS5 (rebuildable index)
```

Существующий `Material.body` — Markdown body исходного файла. Title, category, project, tags, analysis, confirmed memory, actions, policy и revision остаются частью Material. Binary Materials не редактируются как Markdown; их body и extracted text показываются только в существующих read-only представлениях. PR #52 не является зависимостью формата или API редактора; интеграцию с его Workspace выполнять отдельно после объединения.

### CodeMirror 6 и альтернативы

| Вариант | Плюсы | Минусы для этого MVP | Решение |
| --- | --- | --- | --- |
| **CodeMirror 6** | Модульный редактор текста; отдельные пакеты для Markdown, history, команд и keymap; работает в существующем Vite/React frontend. Не требует преобразовывать Markdown в rich-text schema. | Нужно собрать небольшой набор extensions; жизненным циклом `EditorView` управляет React adapter. | **Выбрать.** Минимально достаточен для быстрого plain-text редактора и сохраняет исходный Markdown посимвольно. |
| Monaco | Знакомые VS Code поведение и возможности; богатые editor APIs. | Для заметок избыточен: крупнее runtime/worker integration и больше инфраструктуры, чем нужно для Markdown, undo/redo и find. Не даёт преимуществ, оправдывающих цену в MVP. | Не выбирать. |
| Tiptap / ProseMirror | Комфортное rich-text/WYSIWYG редактирование и extensible schema. | Markdown проходит parse/serialize через внутреннюю document model; не каждое расширение или авторская конструкция round-trip без потерь. Markdown extension в официальной документации отмечен как ранний и имеющий ограничения. | Не выбирать, пока продукт не решит перейти к rich-text UX. |
| `<textarea>` | Минимальный размер и отсутствие editor dependency. | Нужно самостоятельно реализовать selection-aware Markdown commands, history UX, find и долгосрочное расширение. | Не выбирать: быстрый прототип, но не уровень удобства, требуемый для MVP. |

Реализовать CodeMirror 6 напрямую через `EditorView` в небольшом React-компоненте; не добавлять wrapper без измеренной необходимости. Минимальный набор: view/state, Markdown language, commands/history, default keymap, search keymap и небольшая тема Vemi. Точные package versions закрепить lockfile в PR реализации. Официальный CodeMirror guide описывает модульность и необходимость явно подключать, в частности, history; это подходит для узкого набора функций Vemi.

### UX редактора

- В Detail добавить режимы **Редактировать** и **Предпросмотр**; на широком окне — split view, на узком — переключатель.
- Редактировать только Markdown body; Vemi metadata и зарезервированный front matter не показывать как текст буфера и не давать случайно удалить из in-app editor.
- Буфер появляется сразу после открытия; сохранение выполняется автоматически после короткого debounce (ориентир 500 мс) и при явном `Ctrl/Cmd+S`. Показать состояния «Сохранено», «Сохраняется…», «Есть несохранённые изменения» и конкретную ошибку.
- Не блокировать ввод из-за медленного диска. Все записи для одного Material сериализовать; подтверждать сохранение только для той версии буфера, которая действительно была записана.
- `Ctrl/Cmd+Z` / `Ctrl/Cmd+Shift+Z` — undo/redo через editor history; `Ctrl/Cmd+F` — поиск по открытому документу; `Ctrl/Cmd+S` — немедленно сбросить autosave. Preview — отдельная кнопка и не перехватывает editor shortcuts.
- Undo/redo гарантируются в текущей открытой editor session. Между перезапусками восстанавливается текст из recovery draft; весь undo stack не обещается как долговременная история.
- Preview рендерит Markdown без исполнения raw HTML. Разрешить только безопасные URL-схемы; переход по внешней ссылке открывать через системный браузер и явный OS opener.

## 2. Формат Markdown и обратная совместимость

### Текущий формат (v1)

Сейчас `materials/<UUID>/source.md` — не обычный Markdown-файл для внешнего редактора. Rust сериализует Material целиком в JSON, убирает из JSON поле `body`, затем записывает:

```text
---vemi-json
{ JSON с Material metadata/state }
---
{ Markdown body }
```

Парсер Rust требует точный префикс `---vemi-json`. Нельзя отдавать эту структуру за стандартный Obsidian front matter или разрешать React редактировать весь файл: это повредит schema, revision, actions и политики.

### Независимые версии Material и source document

Версии имеют разные смыслы и независимые циклы изменения:

| Поле | Что версионирует | Текущее/следующее значение |
| --- | --- | --- |
| `vault.json.materialFormatVersion` | Схему и семантику доменного Material, общую для Vault. По контексту PR #52 версия `2` включает `TaskStatus::Done`. | Оставить `2`; YAML-переход сам по себе её не меняет. Увеличивать только при несовместимом изменении Material schema/semantics. |
| `sourceDocumentFormat` | Способ сериализации конкретного `materials/<UUID>/source.md`; это версия документа, не доменной модели. | Текущий `1` распознаётся по `---vemi-json`. Будущий `2` — стандартный YAML front matter + Markdown body. Для v2 явно записывать `vemi.sourceDocumentFormat: 2`; не использовать неоднозначное `vemi.formatVersion`. Если Material уже содержит поле `formatVersion`, оно остаётся частью Material schema, не source-document marker. |

Один Vault может иметь `materialFormatVersion: 2` и одновременно source documents формата 1 и 2. Новый код сначала декодирует sourceDocumentFormat в доменный Material schema, валидирует Material invariants, затем использует обычный storage path. Добавление YAML-представления не означает изменение `Material` и не переводит `TaskStatus::Done` в другое состояние. Если потребуется несовместимое изменение полей/семантики Material, его версия независимо станет 3; все конвертеры обязаны сохранять task status и остальные состояния.

### Формат редактора (sourceDocumentFormat 2 proposal)

Только отдельный будущий этап может конвертировать один Material в стандартный Markdown с YAML front matter. Body после closing `---` — обычный Markdown. Пользовательские свойства title/category/project/tags находятся на верхнем уровне, Vemi-служебное состояние — в зарезервированном namespace `vemi`. В этом namespace есть `sourceDocumentFormat: 2`; он содержит остальные поля того же Material schema 2. Не дублировать body внутри front matter или SQLite как источник истины. PR 1 и PR 2 ниже обязаны продолжать читать и писать только текущий v1 без YAML-зависимости и migration.

```markdown
---
title: "Заметка"
category: ""
project: ""
tags: []
vemi:
  sourceDocumentFormat: 2
  id: "<material-uuid>"
  revision: 7
  kind: text
  createdAt: "<RFC3339>"
  updatedAt: "<RFC3339>"
  # остальные Vemi-поля Material, кроме metadata и body
---
# Обычный Markdown
```

Это proposal для валидного `.md` с обычным Markdown body и YAML front matter. `vemi` — зарезервированное поле; пользовательские заметки не должны зависеть от его внутренней структуры. In-app editor продолжает редактировать только body. Изменение зарезервированного front matter внешним редактором переводит документ в conflict; данные нельзя молча нормализовать или отбросить. Уточнить interoperability с Obsidian в ручной проверке до Ready PR формата; не заявлять поддержку пользовательских Obsidian plugins/properties сверх перечисленных полей.

Парсинг и serialization front matter принадлежат Rust storage. Использовать поддерживаемый YAML parser/serializer с ограничением размера и глубины, строгой схемой `vemi`, проверкой Material invariants и round-trip tests. Не реализовывать YAML разбор регулярными выражениями. Неизвестные или повреждённые поля не удалять: оставить файл нетронутым, создать recovery/conflict copy и показать ошибку.

### Совместимость, смешанный Vault и безопасный откат

- PR #54 не меняет ни `vault.json.materialFormatVersion`, ни формат `source.md`. Открытие старого Vault не выполняет migration.
- Будущий reader нового приложения поддерживает Material schema 2 и оба `sourceDocumentFormat` независимо. В mixed Vault каждый source-файл определяется отдельно: v1 — по префиксу `---vemi-json`; v2 — по стандартному front matter и `vemi.sourceDocumentFormat: 2`.
- `vault.json.materialFormatVersion` не переиспользуется для YAML и не повышается из-за YAML. При неизвестной версии Material schema приложение отказывает в открытии/repair с ясной ошибкой, не опускает `TaskStatus::Done` и не переписывает Vault.
- Приложение, которое понимает Material schema 2, но не sourceDocumentFormat 2, должно вернуть `unsupported_source_document_format` и оставить source как есть. Старое приложение, которое не понимает schema 2, отказывает по `materialFormatVersion` ещё до записи. Нельзя пытаться починить неизвестный формат как повреждённый документ.
- Только после отдельного design/interoperability gate будущий converter может мигрировать по одному source-файлу: сделать и проверить backup исходных bytes + SHA-256, декодировать в Material schema 2, проверить полный round-trip (включая status задачи, ID/actions, даты, metadata и policy), атомарно заменить файл. Manifest Material schema остаётся `2`.
- Откат сериализации v2 → v1 повторно кодирует **тот же Material schema 2** в `---vemi-json`; он не понижает `materialFormatVersion` и не теряет Done. Для отката на бинарник, не поддерживающий Material schema 2, одного v1 source backup недостаточно: нужен полный согласованный backup Vault, содержащий schema-2 данные, и бинарник, способный их читать. Никогда не снижать manifest до 1, чтобы обойти проверку старого приложения.
- Converter проверяет результат до replace и сохраняет резервную копию; ошибка до replace оставляет текущий source. Ошибка после replace восстанавливает его из проверенной копии или открывает текущую canonical версию и rebuild индекса. Не менять `.md` расширение и managed UUID directory.

## 3. API Rust / React

Сохранить границу React → `VemiApi` → generated Rust DTO/Tauri contract → `vemi-app` → `vemi-storage`. Не делать filesystem writes из TypeScript, не принимать от renderer абсолютный или vault-relative path.

Предлагаемые операции:

| Операция | Запрос/результат |
| --- | --- |
| `open_editor_document(id)` | Возвращает `id`, body, metadata для заголовка, `revision`, непрозрачный `sourceToken` (SHA-256 canonical source), `sourceDocumentFormat` и возможности editor. В PR 1/2 результат остаётся форматом 1. Не возвращать путь к Vault в DTO. |
| `save_editor_document(id, expectedRevision, expectedSourceToken, body, editSequence)` | Rust проверяет CAS и source hash, лимит текста и Material kind; изменяет только `Material.body`, пишет текущий `---vemi-json` source через существующий storage, обновляет revision/updatedAt и FTS, возвращает новый revision/token и sequence. Никакого YAML parse/serialize в PR 1/2. |
| `open_in_default_editor(id)` | Этап внешних редакторов: Rust сам разрешает managed path по UUID и просит OS открыть стандартный `.md` handler. Renderer не выбирает исполняемый файл/команду. |
| `editor:external-change` | Этап внешних редакторов: событие для активного Material — новая revision/token или состояние `conflict`/`invalid_external_change`. UI сверяет поколение локального буфера перед заменой. |
| `restore_editor_recovery(id)` / `discard_editor_recovery(id, expectedToken)` | Перечисляет и явно восстанавливает либо удаляет только draft для данного ID после подтверждения. |

`VemiApi` расширяется типизированными методами; DTO генерируются из Rust как сейчас. Rust save проверяет одновременно `expectedRevision` и `expectedSourceToken`: revision защищает от устаревшего Vemi клиента, hash обнаруживает изменение `source.md`, которое внешний редактор сделал без увеличения revision. Hash — optimistic concurrency token, не security boundary против злонамеренного процесса. Для PR 1 эта проверка работает поверх существующего v1 document parser и writer.

Очередь autosave на Material — последовательная. Пока save N в полёте, более новое поколение остаётся в буфере и запускается после ack N. Только success обновляет ожидаемую revision/token. Stale response не может заменить текст редактора. При conflict UI хранит локальный буфер и incoming source отдельно и предлагает сравнить, оставить локальное или загрузить файл; «Keep mine» делает новую явную запись с актуальной revision/token после подтверждения.

## 4. Защита от потери текста

### Сохранение и восстановление после сбоя

1. На вводе обновлять CodeMirror buffer синхронно. Через короткий debounce атомарно писать локальный recovery draft в `.vemi/recovery/<UUID>.md` плюс небольшой sidecar с `baseRevision`, `baseSourceToken`, временем и edit sequence. Recovery draft содержит только Markdown пользователя, без секретов и без отправки наружу.
2. После этого выполнять canonical autosave через Rust CAS. Draft не является частью SQLite и не становится Material до успешной canonical записи.
3. Rust пишет temp в той же папке Material, полностью записывает и flush/fsync, делает atomic replace `source.md`, затем обновляет snapshot/FTS/audit в одной SQLite transaction. Не делать delete-then-rename с окном отсутствующего source.
4. Markdown file остаётся источником истины. Если SQLite commit не прошёл после replace, вернуть состояние «сохранено в файле, индекс восстанавливается», не откатывать canonical file из SQLite; повторить index/rebuild. После нормального индекса обновить UI и послать `material:changed`.
5. Удалить recovery draft только если canonical запись и FTS подтверждены, сохранённая revision/token соответствуют последнему edit sequence и draft не успел измениться снова. При аварии на любом промежуточном шаге draft остаётся.
6. При старте найти recovery drafts, сверить с текущей revision/token и предложить восстановить/сравнить/удалить. Никогда автоматически не подменять newer canonical source старым draft.

### Внешнее редактирование и конфликты (только этап 3)

- Watcher Rust следит только за активным `source.md` и его parent directory (внешние редакторы часто сохраняют через rename). События coalesce/debounce; сравнивать SHA-256, не полагаться только на mtime. Не вводить непросмотренный watcher dependency: если нужен новый crate, обосновать его отдельно на storage boundary.
- PR 1/2 watcher не добавляет и не обещает автоматический import. Source hash уже защищает от молчаливой перезаписи: если внешняя программа поменяла файл, Vemi save получает conflict и сохраняет локальный draft.
- На отдельном этапе 3, если внешний editor изменил body, а front matter осталось валидным и неизменённым, сохранить внешнюю версию в recovery, проверить ожидаемые revision/hash, затем провести import body через ту же CAS mutation, атомарную запись и обновление FTS. Собственный atomic save распознаётся по новому hash, чтобы не зациклить watcher.
- Если локальный buffer dirty или есть save in flight, не перезагружать его поверх события. Сохранить обе версии и показать diff/recovery действия.
- Если одновременно изменились source из внешнего editor и Vemi, source token не совпадёт: показать conflict; ни одна сторона не заменяет другую автоматически.
- При изменённом/невалидном front matter, неверной кодировке, превышении лимита или malformed v2 сохранить исходные внешние bytes в conflict recovery, не перезаписывать source, показать точную причину и дать открыть файл внешним editor.
- ОС может передать приложению только Material ID для открытия, а не произвольный path. Не запускать shell command из renderer. Если системный opener недоступен, показать обычную ошибку; не выдавать fake success.

### Поиск

После canonical source replace Rust обновляет SQLite snapshot и FTS в transaction; новые изменения попадают в lexical search сразу после подтверждения save. Если FTS transaction упала, source остаётся сохранённым, показывается status восстановления индекса и search использует последнюю готовую индексацию до rebuild. При restart полный rebuild читает v1/v2 Markdown source и повторно наполняет FTS; recovery drafts не индексируются до явного восстановления.

## 5. План реализации: три небольших PR

### PR 1 — безопасное редактирование Markdown body

- Сохранить текущий `---vemi-json` document format и Material schema 2; YAML dependency, schema migration и UI editor library не добавлять.
- Добавить Rust API/DTO для чтения и изменения только `Material.body` у поддерживаемых text/URL Material. Использовать существующий mutation/atomic storage path; перед записью проверять `expectedRevision` и `expectedSourceToken`.
- В той же операции сохранить весь Material snapshot, увеличить revision/updatedAt штатно и обновить SQLite/FTS; не менять metadata, analysis, confirmed memory, IDs/actions, dates, Task status, policy, sync state или source identity.
- Доказать, что этап помещается в текущие invariants: `Material` полностью читается через v1 parser; mutation меняет только body; существующий `Inner::save` сериализует весь проверенный Material в canonical source, затем обновляет SQLite index. Если это выявляет скрытую необходимость менять другие поля или переформатировать документ — остановиться и пересмотреть контракт, не обходить invariant.
- Тесты: stale revision/hash conflict и неизменность source, успешная запись body, полный round-trip неизменённых полей включая TaskStatus, FTS сразу после save, reopen/restart, index rebuild из source и failure injection до/после atomic replace/SQLite commit.

### PR 2 — CodeMirror 6 и пользовательский редактор

- Добавить CodeMirror 6 компонент для React Detail: быстрый Markdown input, подсветка syntax, history/undo-redo, горячие клавиши, safe preview и понятные состояния сохранения/конфликта.
- Подключить typed `VemiApi`, последовательную autosave очередь, revision+hash CAS и Rust-backed recovery drafts; текст сохраняется в существующий sourceDocumentFormat 1 без миграции.
- Поддержать восстановление recovery после restart и тесты React interactions на FakeApi/storage adapter. Один старый ack никогда не очищает и не перезаписывает более новый buffer.
- Не смешивать editor buffer с текущими metadata/action drafts `useDraft`: они остаются отдельными короткими app drafts; длинный note text хранится Rust recovery store.

### PR 3 — совместимость с внешними Markdown-редакторами (отдельный migration gate)

- Сначала отдельно зафиксировать sourceDocumentFormat 2 YAML schema и проверить parser/serializer interoperability в VS Code и Obsidian на synthetic/copy Vault. Включить все Material schema 2 поля, в частности `TaskStatus::Done`, actions/IDs/dates, policy и metadata.
- Только после явного approval формата реализовать per-Material migration с проверенным backup; не менять `vault.json.materialFormatVersion`, поскольку это serialization-only change. Поддержать mixed sourceDocumentFormat 1/2 и явный отказ старого приложения от неизвестного document format без repair/write.
- Затем добавить Rust open-with-default-app по ID и watcher одного открытого Material; обработать atomic rename, own-save suppression, external body import и conflict compare/restore.
- По результатам review добавлять только необходимый watcher dependency/installer permissions. Если schema migration, Obsidian interoperability и watcher не помещаются в узкий scope или требуют независимых гарантий, разделить этот этап на отдельные PR: RFC/format+converter, затем external editor/watcher. Не сохранять лимит в три PR ценой safety.
- Обновить docs/backup/doctor только в объёме, необходимом для новых recovery/migration файлов.

## 6. Критерии готовности и тесты

### UX и editor

- Символы остаются отзывчивыми при большом допустимом документе; editor сохраняет cursor/selection при autosave ack.
- Markdown body не нормализуется и не проходит lossful parse/serialize на каждом вводе. Preview поддерживает согласованный CommonMark subset и не исполняет HTML/scripts.
- Undo/redo, find, save shortcut и переключение preview не теряют selection или несохранённый буфер.
- Binary Materials не показывают редактируемый body. Ограничения по body bytes/chars совпадают Rust/UI; пробелы, Unicode, CRLF/LF и emoji round-trip проверены.

### Storage, CAS и crash

- Два editor клиента с одной revision: первая запись PASS, stale CAS получает conflict и не меняет ни байта канонического source.
- Для этапа 3: внешнее изменение без revision bump ловится `sourceToken`; обычный внешний body edit импортируется с новым revision, dirty local buffer сохраняется отдельно. PR 1/2 гарантируют detection через CAS/hash и recovery, но не обещают watcher/import.
- Инъекция сбоя до temp flush, до replace, после replace и при SQLite commit: исходник или последняя canonical версия остаётся читаемой; recovery draft не удаляется раньше времени.
- После каждого успешного canonical save и после restart поиск находит обновлённый body; recovery draft до явного restore не попадает в FTS.
- PR 1/2 rebuild index читает существующий sourceDocumentFormat 1, сохраняет IDs/revisions/actions/policies/Task status, обновляет FTS и не переписывает source.
- Для будущего PR 3 mixed sourceDocumentFormat 1/2 rebuild index сохраняет весь Material schema 2 без потерь; backup/hash и per-file migration проверены; retry не удваивает revision.
- Invalid YAML, неизвестный `sourceDocumentFormat` или `materialFormatVersion`, duplicate/invalid front matter, oversized file, read-only disk и simultaneous edit не приводят к молчаливому truncate/overwrite.

### External app и release gate

- PR 1/2 не требуют внешнего editor compatibility и не мигрируют sourceDocumentFormat 1.
- Перед Ready PR 3 VS Code и Obsidian открывают v2 source как обычный `.md`; изменение body проходит round-trip без изменения reserved metadata. Неизменённые v1 source files остаются читаемы в mixed Vault без массовой migration.
- Если внешнее приложение меняет reserved front matter, обе версии сохранены и UI показывает actionable conflict.
- Full relevant Rust/storage tests + UI lint/typecheck/tests/build, docs checks и полный CI выполняются в PR реализации. Этот документальный PR не запускает Rust workspace.
- До merge editor PR: review подтверждает writer ownership Rust, source-of-truth Markdown, CAS/hash conflict safety, recovery retention и реальные внешние редакторы. Manual destructive migration test выполняется только на synthetic/copy Vault.

## 7. Принятые ограничения и источники

- MVP — локальный одиночный пользовательский редактор; нет совместного real-time editing, CRDT, plugins, arbitrary frontmatter schema, multi-cursor collaboration или синхронизации.
- Нет cloud upload, inference, embedding/reindex pipeline или связи с PostgreSQL. Local-only материал не покидает Vault.
- SQLite остаётся индексом/операционным состоянием; канонический body хранится только в Markdown source. Recovery drafts — временная копия восстановления, не второй источник опубликованной версии.
- YAML sourceDocumentFormat 2 и migration — отдельное предложение третьего этапа; PR #54 не меняет текущую схему. До принятия отдельного формата Vault хранит sourceDocumentFormat 1.

Официальные ссылки по редакторам:

- [CodeMirror 6 System Guide](https://codemirror.net/docs/guide/) — модульная архитектура, extensions, базовая конфигурация.
- [Monaco Editor](https://microsoft.github.io/monaco-editor/) — официальный playground/поддерживаемые браузеры.
- [Tiptap Markdown](https://tiptap.dev/docs/editor/markdown) — текущий parser/serializer round-trip подход и ограничения Markdown extension.
