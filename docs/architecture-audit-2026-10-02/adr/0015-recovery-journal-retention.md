# ADR-0015: Recovery and change journal retention

- Status: **Accepted**
- Date: 2026-10-03
- Scope: Vemi Sync V1; implementation requires a separate assignment

## Context
Rebuildable search SQLite не может одновременно быть единственной durable outbox/cursor. Бесконечный log и удаление unknown-outcome работы оба неприемлемы.

## Decision
Отдельный .sync-state/journal.sqlite + durable blob references. Journal-before-send/apply, fsync/atomic checkpoint перед ack. Pending/conflicts max10k/1GiB: при quota pause, не drop. Local resolved/receipts30d; server feed30d/max1GiB/100k; receipts90d/max100k с generation fence перед eviction.

Полные численные limits, алгоритм и UX: [принятые defaults](../../sync-production-defaults.md).

## Alternatives
Хранение только в search index теряет replay identity. TTL для pending теряет данные. Unlimited history отвергнута; backpressure вместо silent eviction.

## Consequences
Missing journal/rollback — quarantine + fresh snapshot, без manufacture base/ID. Body-free terminal receipts отделены от content. Restore drill/RPO/RTO до beta.

## Security/privacy implications
Логи без body, memory, filenames, content hashes, tokens;14d. Backup включает journal, но не credentials. Нельзя возвращать удалённые данные из backup без внешнего erase ledger.

## Migration implications
#15 real filesystem/SQLite fault injection; #51 transaction/outcome retention tests. Generation и read-only recovery mode добавляются в #14 contract, не в production этим PR.

## Нельзя случайно нарушать
Local-only не отправляется. Unknown-outcome/конфликтующие пользовательские данные не удаляются молча. Merge ADR не является реализацией sync.
