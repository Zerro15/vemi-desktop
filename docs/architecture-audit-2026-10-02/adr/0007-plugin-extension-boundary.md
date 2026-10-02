# ADR-0007: Narrow capability-based extensions

- Status: Proposed; no plugin runtime exists today
- Date: 2026-10-02
- Scope: Future importers, model adapters and integrations

## Решение
Treat importers, model adapters and external integrations as separate typed extension points, not arbitrary in-process scripts. Each extension receives only declared capabilities (for example bytes of one selected file or one confirmed Material), has explicit permissions, versioned inputs/outputs and bounded resources. Keep a small built-in adapter registry first.

## Причины
There is no plugin API today. AI model packages are intentionally data, not executable code. Introducing arbitrary plugins prematurely would create a large security and compatibility surface.

## Альтернативы и отказ
- Run third-party code from a package: rejected because it grants broad process/filesystem/network access.
- One universal plugin hook: rejected because ingestion, inference and external actions have different trust and permission needs.
- Build marketplace before stable domain/API: rejected due compatibility and review burden.

## Последствия
When a real extension need appears, define lifecycle, signing/trust, sandbox, permission UI, resource budgets, compatibility and revocation for that capability only. Existing built-in implementations remain the fallback.

## Нельзя случайно нарушать
A model/data package never becomes executable by convention; extensions cannot enumerate the vault or transmit Materials by default; actions with external effects require user confirmation.