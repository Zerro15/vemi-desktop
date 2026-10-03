# Состояние vemi-desktop

## Сейчас работает

- Локальный Rust core, Material Vault, Markdown source, SQLite/FTS и originals.
- React/Tauri shell, typed contract и developer CLI.
- Windows build и offline native smoke входят в CI.

## Пока не реализовано

- Production sync, cloud AI, native cloud auth, mobile, installer и updater.
- Backup/restore UX и масштабные benchmark для больших vault.

## В работе / ближайшее

- [#11](https://github.com/Zerro15/vemi-desktop/issues/11) — восстановление индекса при пропавшем каталоге.
- [#12](https://github.com/Zerro15/vemi-desktop/issues/12) и [PR #17](https://github.com/Zerro15/vemi-desktop/pull/17) — sync protocol/simulator на review; это пока только предложение.
- [#14](https://github.com/Zerro15/vemi-desktop/issues/14), [#15](https://github.com/Zerro15/vemi-desktop/issues/15), [#16](https://github.com/Zerro15/vemi-desktop/issues/16) — отложенные зависимости production sync.

## Известные ограничения

Reindex синхронно сканирует локальный Vault. Markdown — канонический источник Material; SQLite также хранит полные Material snapshots для локальной работы, а не только индекс. Если исчезает вся папка Material, snapshot может быть утрачен — подтверждённый gap в Issue #11. PDF/image content не проходит локальный AI-анализ.

## Последние существенные изменения

- 2026-10-02: принята Material-first local-first foundation #1–#4.
- 2026-10-02: добавлен architecture audit; ADR остаются Proposed.
- 2026-10-03: PR #17 с simulator остаётся открытым на проверке, в main не входит.

## Следующий этап

Исправить подтверждённую проблему восстановления #11. Production sync начинать только после принятия протокола, его зависимостей и отдельного поручения.
