# Vemi Desktop

Local-first Desktop-приложение: React/TypeScript → Tauri 2 → Rust local core → Markdown + SQLite index + local originals.

Для первого запуска читайте [START_HERE.md](START_HERE.md). Текущее состояние: [CURRENT_STATE.md](CURRENT_STATE.md); термины: [GLOSSARY.md](GLOSSARY.md).

В main работают локальный захват, Inbox/Memory, поиск и Windows shell. Production sync, cloud AI, native auth, installer и updater пока не реализованы. Открытая [PR #17](https://github.com/Zerro15/vemi-desktop/pull/17) с протоколом/simulator не означает, что sync уже работает.

- [Архитектура](docs/architecture.md)
- [Material и хранение](docs/material-model.md), [Vault](docs/storage.md)
- [Rust/UI contract](docs/ui-contract.md)
- [Запуск и native smoke](docs/desktop-development.md)
- [CONTRIBUTING](CONTRIBUTING.md)
- [Vemi Roadmap](https://github.com/users/Zerro15/projects/3)
