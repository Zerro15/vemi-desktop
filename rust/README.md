# Rust local core

Rust stable (проверки 1.99), MSRV 1.95 из-за rusqlite_migration 2.6.
Windows требует MSVC C++ Build Tools + Windows SDK; Linux — C compiler для bundled SQLite.

```text
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

vemi-core: Material/domain/ports без I/O. vemi-storage: Markdown vault и SQLite/FTS.
Материалы не отправляются в сеть; metadata и source files читаются локально.
Reindex пока синхронно сканирует managed snapshots (O(n)); watcher/incremental indexing
и benchmarks нужны до больших vault. Это минимальная foundation, без production AI.
Документы: [storage](../docs/storage.md), [domain](../docs/material-model.md).

```text
cargo run -p vemi-cli --bin vemi-dev -- --vault ../local-data/dev capture-text "Title" "Offline note"
cargo run -p vemi-cli --bin vemi-dev -- --vault ../local-data/dev search "note"
```

vemi-app содержит capture/update/confirm/reanalyze use-cases через core ports;
vemi-runtime собирает только local Vault + NoopAnalysis + SystemClock. vemi-cli —
developer interface; каждая команда открывает/закрывает vault, что проверяет restart persistence.
