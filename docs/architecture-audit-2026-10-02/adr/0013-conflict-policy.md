# ADR-0013: Conflict and Trash policy

- Status: **Accepted**
- Date: 2026-10-03
- Scope: Vemi Sync V1; implementation requires a separate assignment

## Context
Timestamp winner и blind last-write-wins могут потерять Markdown, Memory или delete intent.

## Decision
Whole-Material CAS, сохранить submitted и later working candidate до смены head. V1 без auto-merge даже disjoint metadata/tags; identical canonical values можно collapse. Compare / keep mine / use other / keep both. Resolution новый ID/latest base; Trash30d, restore новый Material UUID.

Полные численные limits, алгоритм и UX: [принятые defaults](../../sync-production-defaults.md).

## Alternatives
CRDT/arbitrary Markdown merge требует иной domain и истории. Union tags ломает удаления. Delete-wins скрывает пользовательские edits.

## Consequences
Ложные конфликты допустимы; UI не показывает exception. Resolved candidates30d, unresolved quota-bound и без auto-expiry.

## Security/privacy implications
Recovery candidates не отправляются автоматически. Выбор remote версии не даёт согласия на AI или публикацию ранее private работы.

## Migration implications
#16 строит UX поверх #15 durable recovery; in-place restore не вводится вV1. Original refs и confirmed Memory сохранять, derived source IDs менять при clone.

## Нельзя случайно нарушать
Local-only не отправляется. Unknown-outcome/конфликтующие пользовательские данные не удаляются молча. Merge ADR не является реализацией sync.
