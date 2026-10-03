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
- [#12](https://github.com/Zerro15/vemi-desktop/issues/12) и [PR #17](https://github.com/Zerro15/vemi-desktop/pull/17) — принятый sync design и simulator; [defaults](docs/sync-production-defaults.md), [readiness gates](docs/sync-production-readiness.md).
- [#14](https://github.com/Zerro15/vemi-desktop/issues/14), [#15](https://github.com/Zerro15/vemi-desktop/issues/15), [#16](https://github.com/Zerro15/vemi-desktop/issues/16) — отложенные зависимости production sync.

## Известные ограничения

Reindex синхронно сканирует локальный Vault. Markdown — канонический источник Material; SQLite также хранит полные Material snapshots для локальной работы, а не только индекс. Если исчезает вся папка Material, snapshot может быть утрачен — подтверждённый gap в Issue #11. PDF/image content не проходит локальный AI-анализ.

## Последние существенные изменения

- 2026-10-02: принята Material-first local-first foundation #1–#4.
- 2026-10-02: добавлен architecture audit; его исходный статус был Proposed.
- 2026-10-03: приняты ADR-0005 и ADR-0009–0015; 65 simulator tests. Остальные audit ADR остаются Proposed.

## Следующий этап

Исправить подтверждённую проблему восстановления #11. Первый sync implementation шаг — schema/fixtures часть #14 по принятому контракту, только по отдельному поручению; adapter acceptance зависит от #44. Real vault integration требует исправления #11.
