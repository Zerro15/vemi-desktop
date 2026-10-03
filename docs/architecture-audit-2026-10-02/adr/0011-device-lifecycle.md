# ADR-0011: Device lifecycle

- Status: **Accepted**
- Date: 2026-10-03
- Scope: Vemi Sync V1; implementation requires a separate assignment

## Context
Старый offline ноутбук не должен бессрочно удерживать history или возвращать удалённые данные.

## Decision
Active<30d от durable checkpoint, inactive30–89d, stale>=90d либо cursor ниже floor, revoked немедленно. Heartbeat не продлевает ack lease. Stale/reinstall/clone: новая incarnation + snapshot barrier; unknown devices denied.

Полные численные limits, алгоритм и UX: [принятые defaults](../../sync-production-defaults.md).

## Alternatives
Вечный replay требует вечной history. Revocation по одному last-seen heartbeat не доказывает, что delete применён. Автопубликация после reinstall отвергнута.

## Consequences
Неделя обычно incremental; месяц при expiry snapshot; полгода и годы snapshot/reconciliation. Metadata eager, originals on-demand с явным offline pin.

## Security/privacy implications
Owner/device-bound auth и snapshot; revoke блокирует jobs/files. Скачанные bytes остаются на потерянном устройстве.

## Migration implications
Старые credentials не восстанавливать из backup. #50 реализует lifecycle и authenticated handshake; #15 сохраняет local unknown work при bootstrap.

## Нельзя случайно нарушать
Local-only не отправляется. Unknown-outcome/конфликтующие пользовательские данные не удаляются молча. Merge ADR не является реализацией sync.
