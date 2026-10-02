# ADR-0003: Desktop ↔ Cloud boundary

- Status: Proposed
- Date: 2026-10-02
- Scope: Native client and FastAPI Cloud

## Решение
FastAPI is the only Cloud application API and sole owner of PostgreSQL. Desktop communicates only through an authenticated, versioned HTTPS client boundary. Rust core/domain must not depend on SQL/PostgreSQL or call AI directly. Local-only records are rejected at the outbound adapter unless the exact operation has user consent.

## Причины
Cloud backend already owns accounts, ownership filters, ingestion, taxonomy and semantic retrieval. Desktop owns OS integration and local persistence. A second Rust server would duplicate business rules and widen trust boundaries.

## Альтернативы и отказ
- Desktop connects to PostgreSQL: rejected due credentials, ownership enforcement and schema coupling.
- Desktop calls vemi-ai directly: rejected because backend owns authorization, batching, embeddings and model policy.
- Reimplement server APIs in Rust: rejected because it duplicates FastAPI domain behavior.

## Последствия
Native auth/PKCE and API compatibility belong to separate reviewed contracts. Cloud DTO must not leak local absolute paths. Backend must authorize every remote operation by the authenticated owner.

## Нельзя случайно нарушать
No DB credentials or AI keys in Desktop; no bypass around FastAPI ownership checks; no upload without explicit per-capability permission; no server-only status used as a local truth without a defined mapping.