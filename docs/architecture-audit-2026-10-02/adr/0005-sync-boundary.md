# ADR-0005: Explicit versioned sync protocol

- Status: **Accepted** 2026-10-03; implementation is not authorized by this ADR
- Date: 2026-10-02
- Scope: Desktop ↔ FastAPI Cloud

## Решение
Do not begin sync until a versioned transport protocol specifies stable cross-device identity, ownership, revisions, idempotency, tombstones, conflict resolution, attachment transfer and per-operation consent. Local DB schema and Cloud DB schema remain separate behind adapters. Local-only records have no outbound sync operation.

## Причины
Desktop uses UUIDv7, CAS revisions and soft tombstones; Cloud uses UUID4-style ids, physical delete and no revision/consent fields. A naive CRUD mirror can overwrite edits, resurrect deleted data or upload private material.

## Альтернативы и отказ
- Polling CRUD endpoints without revisions: rejected due lost-update/delete-resurrection risk.
- Treat timestamp as conflict resolution: rejected because clocks do not prove causal ordering.
- Enable all records on login: rejected due explicit local-only semantics.

## Последствия
Protocol must define client/server version negotiation, operation IDs, retry safety, per-field or whole-record conflict behavior, attachment lifecycle, revocation and recovery. Test replay, out-of-order, duplicate and partial failure cases before production rollout.

## Нельзя случайно нарушать
Consent is checked at send time; tombstones are durable until peers acknowledge or retention permits purge; retries are idempotent; rejected/unknown contract versions fail visibly rather than silently discarding data.
## Принятие и уточнение V1
[Production defaults](../../sync-production-defaults.md) и ADR-0009–0015 принимают CAS/feed/snapshot, consent, erase, lifecycle, retention и conflict policy. Остальные ADR-0001–0004/0006–0008 остаются Proposed. Runtime validators/adapters/golden vectors реализуются по #14; существующий simulator не является production code.
