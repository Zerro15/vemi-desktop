# ADR-0006: Share portable UI/domain pieces, not transports

- Status: Proposed
- Date: 2026-10-02
- Scope: Web and Desktop

## Решение
Share only portable components/design primitives and pure domain/view-model logic where it reduces real duplication. Keep platform transport and session adapters separate: browser uses Next same-origin API/cookie; Desktop uses Tauri commands and native identity/API client. Both adapt through explicit use-case interfaces and versioned DTOs.

## Причины
Both clients use TypeScript/React, but have different trust boundaries, storage, navigation, auth and filesystem capabilities. Current Web types encode backend fields while Desktop types are generated from Rust.

## Альтернативы и отказ
- Copy all screens as a shared app package: rejected until product flows/platform capabilities converge.
- Force one HTTP client/auth model: rejected because Tauri/local-first access differs from browser cookie sessions.
- Duplicate all domain decisions per screen: rejected because it invites inconsistent confirmation/privacy semantics.

## Последствия
Extract domain-neutral components after the transport contract stabilizes; use adapters for API, local storage, identity and file selection. Keep accessibility/responsive behavior tests in each host.

## Нельзя случайно нарушать
Portable UI must not perform implicit network writes; platform adapter owns capabilities; never place tokens, local paths or backend-only fields into shared presentation state without need.