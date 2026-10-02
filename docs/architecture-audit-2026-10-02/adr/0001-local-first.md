# ADR-0001: Local-first as the Desktop product invariant

- Status: Proposed
- Date: 2026-10-02
- Scope: Desktop and any future sync/cloud AI integration

## Решение
Desktop must remain fully useful without an account or network. Markdown/local originals are the user data source; SQLite is a derived operational index. Sync and cloud AI are separate capabilities, disabled until the user explicitly enables each. Local-only means no upload, telemetry, or implicit AI transmission.

## Причины
This is the approved target and current foundation: Rust local core owns data access; no network adapter is installed; the two consent flags are independent and default false.

## Альтернативы и отказ
- Cloud-first canonical account: rejected because offline access and local-only storage are primary Desktop requirements.
- One `cloudEnabled` switch: rejected because sync permission does not imply consent to transmit text for AI.
- Automatic sync on sign-in: rejected because it violates explicit opt-in.

## Последствия
Local editing, backup/recovery, retention and migrations must work offline. Sync and AI adapters need per-operation checks and understandable consent UI. Web remains cloud-first and must describe its different storage behavior.

## Нельзя случайно нарушать
Never transmit local-only Material or originals; never infer cloud-AI consent from sync consent, sign-in or a network connection; do not make local capture depend on FastAPI/PostgreSQL.