# Local-first foundation: validation 2026-10-02

Богдан прямо поручил Codex выполнить human-task #1–#4 и разрешил merge после
acceptance, настоящего CI и read-only review без blockers. Облако/server не менялись.

## Исходный M0

Immutable HEAD `065cee9fa0a898eef5a5d32a344386d9ba3ddf07`,
tree `e0e10a44b20c553037f70b661f7dc8de8c6b6a4f`, 65 tracked files.
Original Author `rybin <overg2413@gmail.com>`; attribution в [migration](migration.md).
Все **69 исходных тестов**, fmt и clippy действительно прошли на exact commit:
[M0 audit run](https://github.com/Zerro15/vemi-desktop/actions/runs/36961268728).
Import и исходная frontend rust-core сохранены; source bundle и manifest — в локальном audit.

## Принятые этапы

| PR | Слой |
| --- | --- |
| [#5](https://github.com/Zerro15/vemi-desktop/pull/5) | Material-first architecture/domain/storage decisions |
| [#6](https://github.com/Zerro15/vemi-desktop/pull/6) | vemi-core UUID/error/clock/ports/testkit |
| [#7](https://github.com/Zerro15/vemi-desktop/pull/7) | Material, safe Markdown vault, SQLite/FTS/migrations/UnitOfWork |
| [#8](https://github.com/Zerro15/vemi-desktop/pull/8) | App/use-cases, runtime, CLI, provider ports |
| [#9](https://github.com/Zerro15/vemi-desktop/pull/9) | Rust DTO/dispatcher → generated TypeScript/API contract |
| [#10](https://github.com/Zerro15/vemi-desktop/pull/10) | React/Tauri shell, real IPC/OS file selection/native smoke |

PR #5–#9 объединены через squash после CI; итоговое состояние #10 — в GitHub.

## Проверки текущей реализации

[CI tested source 201522e](https://github.com/Zerro15/vemi-desktop/actions/runs/36966878450):
- 63 Rust теста на Linux и Windows: app 10, CLI restart flow 1, contract 9,
  core 11, migrations/transactions 7, vault/security/recovery 25.
- cargo fmt, clippy all targets с warnings denied, locked dependency checks.
- Rust→TS export byte-for-byte совпадает с committed bindings.
- UI lint, typecheck, 9 tests, production Vite build.
- Windows native fmt/clippy/build; у standalone shell нет отдельных unit tests,
  его реальные commands покрывают contract tests и native E2E.

Windows artifact SHA256:
`C6A0AA1BAD970392BAA7385E6F21C7A821B21B1BDF4EE950248EAA334EC6DDB7`.
Этот CI-built exe действительно запущен локально с WebView2; локального MSVC linker
пока нет. CI Windows воспроизводит сборку; отсутствие локального SDK не подменяется
утверждением о локальной компиляции.

## Реальный offline native E2E

[Harness](../apps/desktop/scripts/native-smoke.mjs) запускает собственное окно с
изолированным debug vault и управляет настоящим WebView2/IPC/Rust. Mock backend: false.
Внешние WebView requests блокируются после подключения CDP; CSP разрешает только
app assets/IPC, Rust runtime не содержит network adapters. Это не тест отключения
сетевого адаптера ОС и не утверждение об отсутствии служебного трафика WebView2 runtime.

Успешно проверены:
1. Capture text → Markdown + SQLite.
2. Restart → FTS search → open → edit metadata → confirm Memory/action.
3. Reanalysis сохраняет confirmed memory и несохранённые черновики; явный reload
   восстанавливает сохранённое состояние. Повторное confirm сохраняет stable action ids.
4. Реальный Windows dialog → небольшая локальная file copy → второй restart → preview original.
5. Soft delete скрывает text из list/search; source.md и originals остаются.
6. Binary original не находится в SQLite snapshot/blob; обе политики false.
7. Два restart, настоящий file dialog; external requests: 0, ошибок UI: 0.

Локальные evidence.json/screenshots сохраняются в ignored native-smoke-output;
фикстуры не заменяют пользовательский vault и не удаляются автоматически.
Windows common-dialog automation поддерживает Value/Invoke patterns и native
WM_SETTEXT/BM_CLICK fallback, ограничена PID собственного test process.

## Review и границы

Один read-only Reviewer проверил architecture/storage/privacy/contract/UI/tests.
Найденный P1 (revision remount терял drafts при analysis) исправлен и повторно
проверен; подтверждённых code blockers не осталось. Полный native smoke выполнен
после исправления.

Markdown — source of truth; SQLite — derived index/operational state.
Originals — ordinary files, non-destructive copy; delete — tombstone, purge нет.
Safe refs/traversal, symlink/reparse checks, SQL literal FTS, malformed data,
corrupt/missing files/SQLite и revision conflicts покрыты Rust tests.

Известные ограничения foundation: синхронный rebuild index при чтении, bounded file
copy/preview, metadata-only PDF/image search, Noop без семантической модели.
Cloud sync/auth/PKCE/production AI, extraction/cascade, Telegram/Google/mobile,
tray/hotkey/installer/updater остаются отдельными будущими задачами.
