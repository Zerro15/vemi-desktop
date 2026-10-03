# ADR-0012: Tombstone and server retention

- Status: **Accepted**
- Date: 2026-10-03
- Scope: Vemi Sync V1; implementation requires a separate assignment

## Context
Удаление tombstone без fencing позволяет старому create/retry воскресить данные; хранить полные deleted payloads вечно нельзя.

## Decision
Trash content30d, content-free tombstone минимум90d. GC transaction проверяет ack/delete seq всех devices либо fences их stale; rotates account history_generation, invalidates sessions/snapshots/queued jobs, затем GC. Base=0 никогда не выводится из отсутствия ранее shared ID.

Полные численные limits, алгоритм и UX: [принятые defaults](../../sync-production-defaults.md).

## Alternatives
Вечный tombstone registry отвергнут. TTL без generation/lease unsafe. Сложные causal vector clocks всех когда-либо существовавших devices пока не нужны.

## Consequences
Редкий forced snapshot после GC — сознательная стоимость простого V1. Strict current generation отсекает старые packets до CAS. Explicit reshare создаёт новый UUID.

## Security/privacy implications
Erase fences replay до physical cleanup; active serving из rollback backup запрещено до generation/erase-ledger recovery. Authenticated owner всё ещё может сознательно импортировать новую копию.

## Migration implications
#14 transport должен включить generation/incarnation и persist ever-published provenance; #51 GC integration tests на реальной БД. Симулятор сам не доказывает DB durability.

## Нельзя случайно нарушать
Local-only не отправляется. Unknown-outcome/конфликтующие пользовательские данные не удаляются молча. Merge ADR не является реализацией sync.
