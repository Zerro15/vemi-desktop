# Первые шаги в vemi-desktop

## Что это за репозиторий

Здесь находится локальное Desktop-приложение Vemi для Windows. Интерфейс написан на
React и TypeScript, системное окно запускает Tauri 2, а работа с материалами и файлами
проходит через Rust. Данные остаются в локальном хранилище пользователя.

## Место в Vemi

~~~text
React / TypeScript → Tauri IPC → Rust app → Material + Vault
                                           ├─ Markdown source
                                           ├─ SQLite index/state
                                           └─ local originals
~~~

Web живёт в vemi-frontend и обращается к FastAPI. Backend — единственная облачная
граница для PostgreSQL и vemi-ai. Desktop не подключается напрямую к PostgreSQL.

## Что уже работает

- Захват текста, URL, PDF и других обычных файлов в локальный Vault.
- Просмотр входящих материалов, редактирование метаданных, подтверждение в Memory.
- Локальный поиск по тексту и метаданным; данные сохраняются после перезапуска.
- Markdown — канонический source Material; SQLite хранит поисковый индекс и полные локальные snapshots. При потере всей папки Material snapshot пока может пропасть — см. Issue #11. Оригиналы хранятся отдельными обычными файлами.
- Реальное Windows Tauri-приложение и Rust/TypeScript contract проходят CI.

## Что пока не работает

В main нет production sync, cloud AI, входа в cloud аккаунт, установщика, автообновления,
mobile-приложения и сетевых integrations. Принятый sync design/simulator описан в
[PR #17](https://github.com/Zerro15/vemi-desktop/pull/17); его наличие не означает,
что синхронизация реализована.

## Основной flow

1. UI передаёт действие через Tauri command.
2. Rust app вызывает use-case из vemi-app.
3. vemi-core проверяет правила Material и revision.
4. vemi-storage сохраняет Markdown source и обновляет SQLite/FTS index.
5. UI получает типизированный результат; никакая сеть автоматически не вызывается.

## Структура проекта

- apps/desktop/src — React UI, API wrapper для Tauri и компоненты приложения.
- apps/desktop/src-tauri — Tauri shell и Rust команды ОС/IPC.
- rust/crates/vemi-core — Material, правила и интерфейсы к хранилищу.
- rust/crates/vemi-app — сценарии захвата, редактирования и подтверждения.
- rust/crates/vemi-storage — Vault, Markdown, SQLite и FTS.
- rust/crates/vemi-runtime — сборка локального приложения из хранилища и use-cases.
- rust/crates/vemi-contract — DTO для UI и генерация TypeScript типов.
- rust/crates/vemi-cli — простой offline-интерфейс разработчика.
- rust/crates/*/tests и apps/desktop/src/test — Rust и UI проверки.

## Как запустить

Нужны Node.js 22+, Rust stable/MSVC и Windows SDK, а для Tauri — WebView2.
Подробности есть в [руководстве по Desktop](docs/desktop-development.md).

~~~powershell
cd apps/desktop
npm ci
npm run desktop
~~~

Для проверки Rust CLI без окна:

~~~powershell
cd rust
cargo run -p vemi-cli --bin vemi-dev -- --vault ..\local-data\dev capture-text "Заметка" "Локальный текст"
cargo run -p vemi-cli --bin vemi-dev -- --vault ..\local-data\dev list
~~~

## Как запустить проверки

~~~powershell
cd apps/desktop
npm run lint
npm run typecheck
npm test
npm run build
~~~

~~~powershell
cd rust
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo run --locked -p vemi-contract --example export-bindings -- --check
~~~

На Windows полный CI дополнительно собирает native executable. Команды smoke и их
ограничения описаны в [Desktop development](docs/desktop-development.md).

## Как сделать типичное изменение

- Новое правило Material или проверка данных: начать в vemi-core.
- Новый пользовательский сценарий: добавить use-case в vemi-app, не переносить правила в UI.
- Сохранение или поиск: менять vemi-storage и тесты Vault.
- Новая Rust-команда для React: обновить DTO/command boundary, затем проверить generated types.
- Визуальная правка: менять React-компонент и тест UI в apps/desktop/src/test.

Сначала найдите существующий символ через поиск по имени. Перед изменением contract
прочитайте [UI contract](docs/ui-contract.md).

## Чего делать не нужно

- Markdown — канонический source Material, но SQLite хранит полный локальный snapshot; потеря папки Material сейчас может повредить восстановление (Issue #11). Не считать этот recovery гарантированным.
- Не отправлять local-only материал, путь к файлу или локальную базу в cloud.
- Не добавлять сетевые вызовы в UI или Rust мимо FastAPI и явного пользовательского разрешения.
- Не менять и не переносить целиком import/grisha-m0.
- Не принимать simulator, mock или Noop за production sync/AI.
- Task/Event/Note остаются производными действиями, Material — основной объект.

## Частые ошибки новичков

- Запускать только npm run dev в браузере и считать это проверкой Tauri: IPC там не работает.
- Менять domain-поля в TypeScript без обновления Rust DTO и generated contract.
- Удалять source/original при soft delete: это tombstone, файлы сохраняются.
- Считать совпадающий revision доказательством, что два материала одинаковы; revision относится к одному Material.

## Ближайшие задачи

- [Desktop #11](https://github.com/Zerro15/vemi-desktop/issues/11) — не терять индексный snapshot при пропаже папки Material.
- [Desktop #12](https://github.com/Zerro15/vemi-desktop/issues/12) / [PR #17](https://github.com/Zerro15/vemi-desktop/pull/17) — принятый sync design и simulator; [defaults](docs/sync-production-defaults.md).
- [Desktop #14](https://github.com/Zerro15/vemi-desktop/issues/14), [#15](https://github.com/Zerro15/vemi-desktop/issues/15), [#16](https://github.com/Zerro15/vemi-desktop/issues/16) — будущая синхронизация и UX; решения приняты, реализация требует выполнения зависимостей и отдельного поручения.
- Полный порядок задач — [Vemi Roadmap](https://github.com/users/Zerro15/projects/3).

## Термины и дальше

Начните с [GLOSSARY.md](GLOSSARY.md). Архитектурные детали: [architecture](docs/architecture.md),
[Material](docs/material-model.md), [storage](docs/storage.md). Процесс изменения описан
в [CONTRIBUTING.md](CONTRIBUTING.md).

## Как попросить ChatGPT/Codex помочь

Передайте номер Issue и этот repository; попросите прочитать START_HERE.md и AGENTS.md,
не расширять scope, выполнить указанные проверки и перечислить изменённые файлы. Например:

~~~text
Работаем над vemi-desktop Issue #11. Сначала прочитай START_HERE.md и AGENTS.md.
Меняй только storage recovery в scope Issue. Запусти проверки из задачи и перечисли файлы.
Не считай открытый PR завершённой задачей.
~~~
