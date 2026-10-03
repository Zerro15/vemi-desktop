# ADR-0010: Cloud erase semantics

- Status: **Accepted**
- Date: 2026-10-03
- Scope: Vemi Sync V1; implementation requires a separate assignment

## Context
Pause нельзя превращать в неожиданную потерю cloud copy; физические backups нельзя обещать стереть мгновенно.

## Decision
Pause сохраняет cloud данные. Explicit material/all-cloud/account erase требует подтверждения, all/account — recent reauth. Fence/revoke немедленно; active cleanup до24h, backup expiry до31 суток. Grace/undo erase нет; обычный Delete использует Trash30d. Peers сохраняют локальные копии приватно.

Полные численные limits, алгоритм и UX: [принятые defaults](../../sync-production-defaults.md).

## Alternatives
Erase при OFF отвергнут из-за потери данных. Молчаливый30-day grace для privacy erase сохраняет нежелательный доступ; вместо него подтверждение перед необратимым fence. Remote wipe peer disks не обещается.

## Consequences
Отдельные UI команды и progress receipt. Повторная публикация только явной новой копией/UUID; источники и recovery refs сохраняются.

## Security/privacy implications
Закрыть все read paths, snapshots, receipt payloads, sessions, индексы и AI outputs. Minimal erase/revoke ledger вне restore snapshot35d; restore без него fail-closed.

## Migration implications
Legacy hard DELETE не использовать как sync delete. #51 вводит tombstone/fence/control semantics; #52 привязывает blob purge к refs и retention.

## Нельзя случайно нарушать
Local-only не отправляется. Unknown-outcome/конфликтующие пользовательские данные не удаляются молча. Merge ADR не является реализацией sync.
