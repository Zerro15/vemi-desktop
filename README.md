# Vemi Desktop

Local-first клиент Vemi: материалы и их оригиналы прежде всего принадлежат пользователю
и доступны на его устройстве. Cloud sync и cloud AI — будущие возможности с явным согласием.

```text
React / TypeScript UI
        ↓
Tauri 2
        ↓
Rust local core
        ↓
SQLite metadata/index/state + local original files
        ↓ optional sync / cloud AI through HTTPS API
FastAPI Vemi Cloud
```

## Состояние

`main` — независимая обычная PR история с Material-first Rust core и local storage.
Работа Григория / `nedjik` сохранена без изменения commit/history/files в
[`import/grisha-m0`](https://github.com/Zerro15/vemi-desktop/tree/import/grisha-m0).
Исходная `vemi-frontend/rust-core` остаётся на месте. Import не является принятой
реализацией Material-first Vemi и не вливается целиком в main.

- [Архитектура и границы](docs/architecture.md)
- [Карта сохранённого M0](docs/grisha-m0-review.md)
- [Следующие задачи](docs/roadmap.md)
- [План CI](docs/ci-plan.md)
- [Workflow команды](CONTRIBUTING.md)
- [Общая доска Vemi](https://github.com/users/Zerro15/projects/3)

Material-first domain принят в рамках поручения Богдана на #1–#4.
План хранения: [Material](docs/material-model.md), [vault](docs/storage.md),
[provenance переноса](docs/migration.md). Проверки/CLI — в [rust/README.md](rust/README.md).
Rust DTO и generated TypeScript описаны в [UI contract](docs/ui-contract.md).
React/Tauri local shell, команды запуска и native smoke — в
[Desktop development](docs/desktop-development.md). Cloud sync/auth/AI integration не реализованы.
Результаты M0 tests, Linux/Windows CI, review и реального native E2E — в
[foundation validation](docs/foundation-validation.md).
