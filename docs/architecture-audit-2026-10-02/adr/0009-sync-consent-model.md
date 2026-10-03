# ADR-0009: Sync consent model

- Status: **Accepted**
- Date: 2026-10-03
- Scope: Vemi Sync V1; implementation requires a separate assignment

## Context
Login, подключение устройства и разрешение конкретного Material имеют разные последствия. Полученный envelope не может выдать согласие за пользователя.

## Decision
Account Cloud gate + device capabilities + независимые per-device Material sync/AI grants + проверка epochs перед send/commit/worker. Все defaults OFF. Default действует только на новые captures; локальный override сильнее. Local-only выключает оба. Batch library opt-in явный; account-wide stop — отдельный fence.

Полные численные limits, алгоритм и UX: [принятые defaults](../../sync-production-defaults.md).

## Alternatives
Только account grant проще, но раскрывает старую private библиотеку. Только per-Material без account/device gates плохо отзывается. Автонаследование чужих permissions отвергнуто.

## Consequences
Два переключателя Material и понятный local-only shortcut; управление устройствами отдельно. AI-only не называется local-only, не создаёт sync record.

## Security/privacy implications
Server owner из credentials; grants не дают cross-account доступа. Global deny требует новых epochs; pause одного устройства не отзывает другое.

## Migration implications
Старые записи не включать автоматически. Stored flags — local intent, не серверное доказательство; #14 добавляет versioned provenance и session fencing.

## Нельзя случайно нарушать
Local-only не отправляется. Unknown-outcome/конфликтующие пользовательские данные не удаляются молча. Merge ADR не является реализацией sync.
