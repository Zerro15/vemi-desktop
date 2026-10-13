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

## Vemi Flow: Zero-Friction UX spike

Поручение Богдана, 2026-10-13. Base: `59a1ba3848c4c84e2cd36b0df59880d060112a03`
(main с Notes/CodeMirror #58). Это изолированный UI spike, связанный с вопросами
[dogfood #44](https://github.com/Zerro15/vemi-desktop/issues/44). Семидневный human dogfood
не выполнялся и не закрывается этим PR. Установленная Vemi и пользовательский Vault
не использовались. Сценарии прослежены по коду и проверяются на synthetic harness.

### Аудит: что доказано и что ещё проверить

GREEN — наблюдаемое поведение кода и синтетические regression tests. YELLOW — гипотеза
о пользе, требующая реального dogfood. RED — непроверенные platform/data guarantees.

| Сценарий | Текущий main: действия и ожидания | Spike / следующий integration PR | Оценка |
| --- | --- | --- | --- |
| Записать мысль из Входящих | Главная → фокус текста → ввод → Save: 4 действия; capture, затем list refresh | Открыть панель → ввод в готовом фокусе → Save: 3; закрыть/разобрать позже | GREEN код/прототип; YELLOW экономия в интеграции |
| Мысль уже на Главной | Фокус → ввод → Save: 3; автозаголовок уже есть | Открыть панель → ввод → Save: 3 | Нет обещания сокращения |
| Сохранить одиночную ссылку из Входящих | Главная → отдельное поле URL → вставка → Save: 4; вставка в Text не даёт URL Material | Панель → вставка → явный выбор URL → Save: 4 | Удобнее распознавание, число действий не уменьшено |
| Найти старую заметку | Ctrl+K → ввод → открыть: 3; debounce 200 мс и search IPC | Прототип палитры → ввод → Enter → открыть: 4; arrows работают | Главное преимущество — keyboard selection, не число действий; текущий Ctrl+K сохранён |
| Разобрать одно входящее | Входящие → открыть → проверить/отредактировать память → Confirm: минимум 4; возможно дополнительный выбор action | В этом spike без изменения; capture не требует сразу разбирать | YELLOW: отдельный короткий triage шаг позже |
| Продолжить незавершённую работу | Вспомнить нужный раздел/слово → найти → открыть; минимум 3, зависит от контекста | Recall предлагает до 5 источников с причиной; 1 открытие после готовой рекомендации | YELLOW; production Recall отсутствует |
| Ошибка capture | Черновик остаётся; обычный Save снова доступен; нет durable request ID | Все IPC-ошибки консервативно uncertain; проверить входящие, затем явно разрешить и выполнить новый Save | GREEN защита от автоматического повтора; RED idempotency capture отсутствует |

Единица действия здесь — один переход/фокус, один ввод или paste, одно подтверждение.
Число физических нажатий клавиш и время чтения не измерялись. Нет заявления об ускорении
IPC/storage. Capture всё ещё выполняет локальный анализ application layer. Ожидания
чтения, анализа и list refresh нельзя убрать одной компактной формой.

Подтверждённые friction points и relevant files:

- `App.tsx`: три capture поля; автоматический title через UTF-16 `slice(0, 200)` уже
  существует; URL определяется отдельным полем, не paste. Нет capture autofocus.
- `App.tsx::operate`: успешный capture выбирает Detail и ожидает refresh; это прерывает
  серию записей. При ошибке черновик сохранён, но новая попытка не отличает неизвестный
  результат от гарантированного отказа.
- `vemi-app::App::capture`: canonical repo.capture предшествует анализу; ошибка после
  публикации может скрыть успешно созданный Material. UI не может доказать отсутствие
  записи по error code. Новый frontend receipt не является серверной идемпотентностью.
- `Detail.tsx`: редактирование body, организация, память и suggestions находятся в одной
  карточке; пользователь видит много решений сразу. Уже есть recovery draft, close guard,
  сохранение выбора suggestions и confirmations; spike их не заменяет.
- `drafts.ts`: capture/metadata drafts app-local; они не входят в Vault backup. Отказ
  localStorage явно требует копирования текста. Защита новой панели тоже имеет этот предел.
- `alpha-product-audit.md`: часть исходных проблем уже исправлена; не считать их новыми.
  `alpha-dogfood.md` устарел в утверждении об отсутствии PDF text search: main уже содержит
  локальное извлечение PDF и prefix FTS. Нужен отдельный актуализирующий docs PR.

### Проверяемые паттерны других продуктов

Официальные страницы прочитаны 2026-10-13 через TinyFish; рекламные обещания не считаются
доказательством качества. Сравнение не означает feature parity или копирование интерфейса.

| Источник | Полезный паттерн | Решение для Vemi и проверка |
| --- | --- | --- |
| [Obsidian Quick switcher](https://obsidian.md/help/plugins/quick-switcher) | Keyboard search/open и recent при пустом запросе; Enter без совпадений умеет создавать | Recent + arrows; в Vemi Enter никогда не создаёт из search. Regression test для no-results |
| [Raycast Quicklinks](https://manual.raycast.com/quicklinks) | Поиск shortcuts рядом с командами, явные имена/actions | Разделённые results и безопасные команды. Не переносить autofill из других программ/clipboard |
| [Tana Capture](https://outliner.tana.inc/learn/features/tana-capture) | Быстрый захват во входящие и дальнейшая обработка | Capture отделён от confirm. Страница сообщает о замене Capture на Tana Mobile; не считать старое приложение текущим эталоном |
| [mymind](https://mymind.com/) | Обещание сохранения без обязательных folders/tags | Пустые project/category/tags допустимы при capture; поиск работает до confirm. Не обещать magic/AI organization |
| [Notion search](https://www.notion.com/help/search) | Недавно открытые и переходы между разделами в search | Прототип recent и navigation callbacks; без скрытого tracking внешних приложений |

### Quick Capture: реализованный контракт взаимодействия

[QuickCapture.tsx](../apps/desktop/src/flow/QuickCapture.tsx) принимает только существующие
`VemiApi.captureText/captureUrl` и host callbacks close/reviewInbox. Нового domain/storage
API нет. UI использует один Textarea и складывает необязательный title в details. Title
из первой непустой строки ограничивается 200 Unicode scalar values, emoji не разрезаются.
Исправленный title проверяется до IPC; body сохраняется точно, без trim. Text — default.
Одиночный HTTP(S) URL без credentials/backslash/пробелов только включает предложение
выбрать URL. Выбор типа сам ничего не пишет; затем нужен Save. В URL capture пустой body
и выбранный URL с удалёнными внешними whitespace. Mixed text остаётся Text.

Focus: textarea сразу, Tab остаётся в dialog, close возвращает фокус opener. Enter делает
newline; Ctrl/Command+Enter сохраняет, repeat и IME composition не запускают capture.
Escape закрывает с черновиком; во время pending закрытие заблокировано. Success сообщает
«Сохранено во входящие», не «подтверждено в памяти». Только явная «Ещё мысль» начинает
пустой capture. Светлая/тёмная темы и 360px поддерживаются scoped CSS.

State machine в [capture.ts](../apps/desktop/src/flow/capture.ts):

```text
editing --validate + persist pending intent--> pending --IPC success--> saved
                                                | error/process restart
                                                v
                                            uncertain
                                                | пользователь проверил входящие/поиск
                                                v
                                            editing --новый явный Save--> pending
```

Синхронный ref gate блокирует два submit одного render. Локальный attemptId принадлежит
одной попытке; поздний ответ после remount пишет только при совпадении сохранённого
attemptId и pending/uncertain state, поэтому не перезаписывает более новый черновик.
Это UI bookkeeping, не request ID/idempotency key backend. Перед вызовом API сохраняется
pending intent в отдельном app-local key; при quota/отказе его записи IPC не вызывается.
Pending после restart становится uncertain, без повтора. Readonly текст остаётся
доступен для выделения/копирования; uncertain heading получает фокус. Любой API error — uncertain,
так как публикация могла предшествовать ошибке анализа/IPC. Черновик не очищается. Raw
error details не отображаются. Повтор разрешается лишь после checkbox «проверил: записи
нет», отдельной кнопки разрешения и нового Save. Проверка пользователя не доказывает
идемпотентность: исходная backend операция могла продолжаться. При сомнении не повторять.
Saved receipt содержит только ID/title и исходный черновик; ошибка записи receipt после
успеха оставит pending intent, что безопасно ведёт к uncertain после restart.

Это один mounted capture owner. Два окна/экземпляра с одним key пока не поддерживаются;
integration должен сериализовать все capture через один coordinator. localStorage —
best-effort local draft, не canonical journal, не fsync/power-loss guarantee и не Vault
backup. Повреждённый/нечитаемый draft не перезаписывается: новые записи заблокированы
до ручного восстановления. В первой интеграции нужен экспорт такого черновика.

### Command Palette: самостоятельный read-only прототип

[CommandPalette.tsx](../apps/desktop/src/flow/CommandPalette.tsx) использует только
существующий search API (limit 20) и callbacks open/navigate/quickCapture. Host передаёт
до 5 recent, полученных исключительно от явных открытий Vemi; prototype использует
synthetic fixtures. Никакого нового listener или изменения Ctrl+K в main. Shortcut для
production palette ещё не принят: до принятия Ctrl+K остаётся текущим search переходом.

- Input Enter запускает только поиск, включая no-results. «Новая заметка…» — отдельная
  команда, открывающая Quick Capture, без переноса search query в capture автоматически.
- ArrowDown из input выбирает первый result; Up/Down в results и Enter открывают.
- Пустой input показывает recent; load/error/empty явно различаются. Устаревшие ответы
  не заменяют свежие; ответ после unmount игнорируется. Удалённые results исключены.
- Переходы Главная/Входящие/Память/Поиск/Настройки безопасны, но host сначала должен
  пройти существующие editor flush/close guards. Delete/confirm, AI и команды shell
  в palette отсутствуют. Нет автозапуска команд при вводе.

### Recall: объяснимый алгоритм на synthetic inputs

[recall.ts](../apps/desktop/src/flow/recall.ts) — чистая функция, не production feature.
Input projection описывает source Material, явный pin/return/snooze/dismiss, lastOpened
только из Vemi и подтверждённые Task status/due после #52. Это не второй источник истины
для actions: их состояние обязано читаться из canonical-derived API, не UI-кеша.

Сначала исключить deleted, dismissed для текущего intentVersion и ещё не наступившие
returnAt/snoozedUntil (даже pinned). Затем выбрать сильнейшую причину, не суммировать:

| Сигнал | Score | Объяснение |
| --- | --- | --- |
| Explicit pin | 500 | Вы закрепили материал |
| Наступило returnAt | 400 | Вы просили вернуться |
| Подтверждённая todo с due раньше локального today | 300 | Прошедший срок |
| Подтверждённая todo на today | 250 | На сегодня |
| Подтверждённое незавершённое action | 200 | Осталось действие |
| Project с незавершённым действием | 150 | Незавершённый проект |
| Явно открыт за последние 7 дней | 100 | Недавно открывали |

Done и proposed tasks не дают task score. Материал с done task может вернуться из-за
отдельного pin/recent, с соответствующей правдивой причиной. Старость сама по себе не
даёт score. Уникальные source IDs, максимум 5 карточек; tie-break по ID, без зависимости
от locale. now и local today передаёт host: пересчёт в полночь и после wake/focus.
intentVersion меняется только при новой явной просьбе/содержательном action intent,
не при body/title edit: dismissal не должен исчезать от autosave. До реализации нужно
отдельно согласовать хранение user attention state, privacy, backup и reset. Ни ranking,
ни fixtures не читают другие программы, clipboard или настоящий Vault.

Synthetic tests опровергают: completed/proposed resurfacing; dismissal после title edit;
досрочный snooze/return; deleted/pinned resurrection; недетерминированные ties; больше
5 результатов; повтор одного source. `unfinishedProject` в fixtures предполагает
проверенную upstream-проекцию: её корректность ещё не доказана.

### Как проверить и посмотреть

В `apps/desktop`: `npm ci`, `npm run dev`, затем открыть
`http://127.0.0.1:1420/flow.html`. Harness создаёт только синтетические объекты в памяти
и отдельный WebView/browser localStorage key. Он никогда не создаёт `TauriApi` и не
подключается к Vault. Перезапуск страницы сохраняет draft/uncertain marker, но сбрасывает
synthetic inbox; это тест неопределённости, не доказательство native persistence.

Полный UI gate: lint, typecheck, tests, build. Опциональный отдельный harness build:
`npx vite build --config flow.vite.config.ts` (output `dist/flow`, не production entry).
Browser smoke: запустить отдельный Vite на 1439 и
`node scripts/flow-smoke.mjs`; используется headless Edge с новым профилем. Он проверяет
focus/Tab (включая pending после button Save), Ctrl+Enter, palette search, mobile overflow,
dark mode и uncertain remount, блокирует внешние HTTP requests и сохраняет
[synthetic screenshots](../experiments/vemi-flow/screenshots). На текущем Windows host
antivirus внедряет собственный script: его запросы тоже блокируются и отдельно учитываются,
не приписываются прототипу. Неожиданный внешний запрос другого происхождения проваливает smoke.
Native Tauri capture и физический power loss этим harness не проверены.

Локальный gate spike: 26 Flow tests и полный UI suite 102/102 с `--maxWorkers=1`, lint,
typecheck, production build, harness build, browser smoke и docs/link check прошли.
Первый параллельный прогон во время browser smoke получил 5-секундный timeout в уже
существующем Notes recovery test; тот же test отдельно и полный последовательный suite
прошли. Notes исходники/таймауты не изменены; CI должен подтвердить обычный параллельный gate.
Независимый reviewer нашёл и перепроверил исправления late-result draft overwrite и
pending focus escape; оба сценария теперь имеют regression coverage.

### Интеграция и границы параллельных PR

- [#62 performance](https://github.com/Zerro15/vemi-desktop/pull/62) OPEN: меняет App,
  Detail и обработку material:changed. В spike эти файлы и их tests не меняются. Первый
  integration PR — после принятия #62: один modal owner, согласование busy/flush guards,
  capture result передаётся в актуальный mutation/event flow ровно один раз; uncertain
  не подавляет независимые events. Сохранить текущий capture draft до явного переноса.
- [#52 Tasks](https://github.com/Zerro15/vemi-desktop/pull/52) OPEN: task source/CAS,
  status/due и task listing принадлежат той ветке. Recall production ждёт её API и fresh
  projection, не импортирует незавершённые types.
- [#59 RFC](https://github.com/Zerro15/vemi-desktop/pull/59) и
  [#61 contract](https://github.com/Zerro15/vemi-desktop/pull/61) OPEN Draft: Nearby journal
  не даёт idempotency обычному capture. Ничего из этих веток не переносится. #61 тоже
  добавляет раздел architecture.md; при последующей интеграции сохранить оба раздела.
- #57 Dev CLI не меняется. Notes Editor main сохраняется без изменений.

Следующие небольшие PR: (1) integrate Quick Capture после #62 + native synthetic smoke;
(2) принять shortcut scheme и интегрировать palette с editor guards/ограниченным recent;
(3) отдельный attention-state design и synthetic/native reliability tests; (4) opt-in
Recall после #52, с dismiss/snooze/reset и объяснениями. System-wide shortcut, clipboard
watcher, background capture, network и AI не входят в эту последовательность.

Критерии проверки пользы: dogfood сравнивает completion rate без потерь/дубликатов,
действия из неглавных разделов и время до первого ввода/подтверждения; не число новых
кнопок. Цель интеграции: 3 действия text capture из любого раздела, 0 extra submit при
двойном Save/IME, 0 auto retry при неизвестном результате; поиск никогда не создаёт.

Три следующие гипотезы для dogfood: (1) «Карточка продолжения» хранит явную следующую
мысль пользователя рядом с проектом, а не только lastOpened; (2) разбор входящих за
30 секунд оставляет исходный материал нетронутым и предлагает одно решение за раз;
(3) «Почему я это сохранил» — необязательная строка собственного контекста сразу после
успешного capture, searchable и без обязательной классификации. Каждая требует отдельного
поручения и проверки пользы; storage/schema сейчас не меняются.
