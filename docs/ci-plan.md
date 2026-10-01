# План проверок

В main сейчас только документация и GitHub templates. Исполняемого workflow нет:
проверять cargo или UI пока нечего. Для каркаса: Markdown/ссылки, отсутствие секретов,
`git diff --check`, подтверждение Git history и GitHub настроек.

После первого Rust workspace PR добавить реальный workflow на PR/push main:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Версии toolchain и working directory выбрать по принятому workspace; не считать
69 объявлений тестов в import доказательством успешного CI main. Unit/integration tests
должны использовать изолированные SQLite/local files и не отправлять материалы в cloud.

После появления React/Tauri UI добавить lint, typecheck и build через выбранный npm/pnpm
lockfile, затем реальный Windows dev build/smoke. Подтвердить UI/native boundary, ошибки,
local-only режим и отсутствие встроенных credentials. Cloud smoke — только по отдельному
согласованному scope с тестовыми данными и явным разрешением.

Включать required CI checks в branch protection только после их появления и реального
успешного запуска. Release/signing/updater и server deployment — отдельные задачи.
