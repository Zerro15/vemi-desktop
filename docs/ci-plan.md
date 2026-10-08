# План проверок

Workflow `.github/workflows/checks.yml` автоматически выполняет `docs`, `ui` и
`rust-linux` на repo-scoped self-hosted runner `vemi-home` для human PR из этого же
репозитория и push в `main`. PR из external fork, PR от bot account и PR-события,
инициированные bot actor, на persistent home-server не запускаются. Feature-branch
push не запускает CI. Для private forks GitHub setting `run_workflows_from_fork_pull_requests`
выключен; он не позволяет fork PR запустить изменённый самим PR workflow. YAML guard
остаётся дополнительной проверкой. Actions в `checks.yml` закреплены за проверенными
полными commit SHA; обновлять их следует отдельным осознанным изменением.

`rust-windows` остаётся manual-only через `workflow_dispatch` на `windows-latest`.
`windows-desktop` (включая MSI build) также доступен только через
`workflow_dispatch`; это не эквивалент автоматическому Windows gate. Native offline
smoke остаётся отдельной ручной проверкой реальным Windows окном по
[desktop-development.md](desktop-development.md), с screenshots/JSON evidence.
Этот режим выбран из-за billing/spending-limit для private repo и экономии
GitHub-hosted minutes; ручной Windows gate не считается автоматической проверкой.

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
