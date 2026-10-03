# ADR-0014: File transfer limits

- Status: **Accepted**
- Date: 2026-10-03
- Scope: Vemi Sync V1; implementation requires a separate assignment

## Context
Локальный Desktop уже ограничивает original32MiB. Multipart до появления измеренного спроса усложнит integrity/retry.

## Decision
V1 <=32MiB inclusive, streaming whole-object PUT/retry from0, 2 uploads/device,24h session TTL, SHA256+size commit/download checks. Same-owner dedup после authorization. Originals on demand, pin offline явно.

Полные численные limits, алгоритм и UX: [принятые defaults](../../sync-production-defaults.md).

## Alternatives
Неограниченные whole-file uploads ведут к повторным гигабайтным transfers. S3 multipart/chunk abstractions отложены до V2 capability; не повышать лимит без измерений.

## Consequences
Большой файл остаётся локальным с actionable error. Canonical descriptor не содержит paths/URLs/credentials. Future negotiated transfer capability сохраняет Material identity.

## Security/privacy implications
Untrusted MIME/name, signature checks/quarantine, unknown octet-stream, sandbox preview. Нет cross-account hash oracle, raw downloads через проверку grants/reference.

## Migration implications
#52 добавляет lifecycle/quotas/reference-safe cleanup; #14 golden fixtures проверяют0,32MiB,32MiB+1. Current Cloud uploads не становятся sync API.

## Нельзя случайно нарушать
Local-only не отправляется. Unknown-outcome/конфликтующие пользовательские данные не удаляются молча. Merge ADR не является реализацией sync.
