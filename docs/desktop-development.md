# Desktop development и offline smoke

Стек: React/TypeScript + Tauri 2 + Rust local core + Markdown vault/SQLite.
Node 22.12+ (проверено 24.13), Rust stable (1.99), Windows MSVC C++ Build Tools + SDK,
WebView2 runtime. Нет installer/updater, cloud auth/sync или production модели.

```text
cd apps/desktop
npm ci
npm run lint
npm run typecheck
npm test
npm run build
npm run desktop
npm run desktop:build
```

Нативный dev: `tauri dev`, Vite localhost:1420 + реальный Rust. Browser `npm run dev`
без Tauri показывает ошибку доступности storage; browser mocks не доказывают Desktop.
No-bundle build создаёт executable, без installer/updater. Debug portable:
`npm exec tauri build -- --debug --no-bundle -- --locked`.

## Windows Alpha installer
Windows CI выпускает MSI artifact для версии `0.1.0-1`; скачайте его из успешного
workflow run `Checks` и запустите установщик. Runtime не требует Rust, Node.js, Python или
MSVC. Для webview нужен Microsoft Edge WebView2 Runtime; Tauri installer использует
bootstrapper и может скачать runtime, если он ещё не установлен.
Числовой prerelease `-1` нужен формату MSI; интерфейс явно помечает эту сборку как Alpha.

Alpha MSI пока не подписан сертификатом. Windows SmartScreen может показать предупреждение
об издателе; это ожидаемо для неподписанной сборки. Не отключайте SmartScreen глобально.
Auto-update в Alpha не включён: устанавливайте новый MSI вручную.
CI Windows собирает exe, который можно скачать и запустить без локального MSVC.

Vault по умолчанию: Tauri app_local_data_dir (`org.vemi.desktop`)/vault.
Текст/память — `materials/<UUID>/source.md`, binary originals — `originals/<UUID>/source.ext`.
Settings показывают независимые consent flags; их установка не отправляет данные.
Noop analysis не заменяет пользователя и не оценивает semantic quality.

Текстовый слой PDF извлекается локально отдельно от редактируемого текста материала: в поиск
попадает только производный текст, исходный PDF остаётся побайтно неизменным. Извлечение
ограничено PDF до 8 MiB, 200 страницами и текстом до 1 MiB; сканы не проходят OCR. Если PDF повреждён,
зашифрован, слишком велик или содержит неподдерживаемый текст, он всё равно сохраняется,
а карточка показывает состояние поиска.

## Native smoke (Windows)

```text
npm run native:smoke -- src-tauri/target/debug/vemi-desktop.exe
```

Harness запускает реальное debug окно, подключается к WebView2 через localhost CDP,
кликает React UI, выбирает файл реальным OS dialog через UI Automation, делает два
restart и проверяет файлы, SQLite/FTS и tombstone. External requests блокируются,
любая попытка внешней передачи проваливает smoke. Нет mock backend и file-path backdoor.
Evidence JSON и screenshots — `native-smoke-output/` (ignored, только test fixtures).
Debug-only VEMI_SMOKE_VAULT изолирует тесты; release всегда использует app-owned vault.
Скрипт завершается закрытием только своего процесса; тестовые данные сохраняет для audit.

Базовый UX: capture text/URL/file → inbox → metadata/confirm Memory → search;
Memory сохраняет пользовательские правки при reanalysis. Delete — только tombstone,
оригинал/source остаются; purge/restore UI — отдельный будущий scope.
При conflict поля остаются до явного reload; missing original/corrupt vault не стираются.

Generated contract проверяется отдельно Rust CI: `cargo run -p vemi-contract --example
export-bindings -- --check`. UI и native shell не импортируют domain structs.
