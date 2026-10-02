# ADR-0002: Material as the canonical user-owned domain entity

- Status: Proposed
- Date: 2026-10-02
- Scope: Desktop, Cloud, Web and AI adapters

## Решение
Material is the stable domain concept and identity boundary. Preserve distinct internal representations when needed, but define one explicitly versioned transport mapping. Analysis is a proposal; confirmed Memory belongs to the user's accepted Material state. Task/Event/Note are derived entities/actions with a source Material reference and their own confirmation lifecycle.

Desktop Markdown remains the local source snapshot. PostgreSQL remains Cloud persistence. Neither database schema is prescribed as a replica of the other.

## Причины
Current internal models serve different runtime needs. Forcing identical schemas would either weaken the local core or couple Cloud to filesystem internals. Yet current UUID/type/lifecycle differences make direct transport unsafe.

## Альтернативы и отказ
- Share one ORM/domain struct across services: rejected because Rust local storage, Pydantic API and SQL rows have different persistence/ownership needs.
- Treat analysis output as confirmed knowledge: rejected because model suggestions are not user approval.
- Make Tasks/Events/Notes the primary object: rejected because they derive from source Material and need traceable provenance.

## Последствия
A transport DTO must map identity, kind, metadata, body/attachment refs, revision, tombstone, analysis, confirmed fields and derived actions. Unknown fields/versions need deterministic compatibility behavior. Tests should compare contract fixtures or generated schemas.

## Нельзя случайно нарушать
Never silently drop fields or reinterpret kind/status across adapters; never overwrite confirmed edits with reanalysis; never expose a local path or cloud file reference as a portable identity.