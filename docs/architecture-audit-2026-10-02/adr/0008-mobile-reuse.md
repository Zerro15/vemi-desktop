# ADR-0008: Mobile reuses the domain contract, not the Desktop shell

- Status: Proposed
- Date: 2026-10-02
- Scope: Future mobile client

## Решение
Start mobile strategy after Material identity, auth and sync boundaries are stable. Reuse versioned domain/wire contracts and selected portable TypeScript UI. Build a mobile-specific platform adapter and secure storage/filesystem integration; do not embed Tauri Desktop architecture wholesale. Responsive Web remains an interim mobile-web surface, not native readiness.

## Причины
Web currently has responsive CSS but depends on Next/browser APIs/cookies. Desktop relies on Tauri IPC, Rust core, local vault and OS file integration. Neither directly supplies mobile permissions, lifecycle, background transfer or secure-store behavior.

## Альтернативы и отказ
- Declare responsive Web as native-mobile readiness: rejected because it does not provide mobile offline vault/OS integration.
- Port all Tauri code unchanged: rejected because permissions, storage and application lifecycle differ.
- Fork business semantics for mobile: rejected because Material/sync rules must remain consistent.

## Последствия
Plan mobile only after shared domain and sync contracts are tested. Decide local encryption/backup, background sync, attachment limits, accessibility and app-store lifecycle as a separate platform ADR before implementation.

## Нельзя случайно нарушать
Mobile may not bypass ownership or consent rules; no background transfer before opt-in; local-only must remain local; native secrets must use platform secure storage.