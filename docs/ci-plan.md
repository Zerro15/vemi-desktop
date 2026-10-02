# План проверок

Checks выполняет docs validation, Rust fmt/clippy/tests на Linux/Windows,
byte-exact generated contract check, UI lint/typecheck/tests/build и native Windows
fmt/clippy/tests/no-bundle debug build. Workflow `.github/workflows/checks.yml`.
Native offline smoke выполняется отдельно реальным Windows окном по
[desktop-development.md](desktop-development.md), с screenshots/JSON evidence.

При настройке 2026-10-01 GitHub branch protection API вернул 403: private repo требует
GitHub Pro. Review/запрет force push и заморозка import сейчас закреплены в workflow,
но не обеспечены protection на сервере. Auto-delete branches выключен; repo остаётся private.
После появления доступного protection включить review и запрет force/delete для main,
а import branch заморозить. Это ограничение тарифного плана, не CI failure.

Rust workspace (`rust/`) на PR/push:

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo run --locked -p vemi-contract --example export-bindings -- --check
```

Rust stable/MSRV описаны в rust/README.md. Immutable M0 audit реально подтвердил
69 tests + clippy + fmt: run 36961268728. Этот результат относится к архиву;
тесты Material foundation считаются отдельно. Все storage тесты — изолированные файлы/DB.

React/Tauri (`apps/desktop/`): npm ci → lint → typecheck → tests → build.
Windows native job собирает portable debug exe; артефакт можно запустить локально с WebView2.
Browser UI tests используют явно обозначенный fake только для UI; они не заменяют native smoke.
Cloud smoke — отдельный scope с явным разрешением; сервер и staging здесь не меняются.

Включать required CI checks в branch protection только после их появления и реального
успешного запуска. Release/signing/updater и server deployment — отдельные задачи.
