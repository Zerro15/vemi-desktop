# Vemi Sync: production readiness gates

Design accepted 2026-10-03; **production sync отсутствует**.
[Defaults](sync-production-defaults.md) и ADR-0005/0009–0015 — нормативные решения.
Ни один зелёный simulator test не заменяет real-store/network/security проверки ниже.

## MUST before implementation

- [x] Приняты consent, pause/erase, Trash, conflict, file и retention решения.
- [x] Определён history generation/lease/snapshot barrier перед compaction/rollback.
- [x] Owner определяется credential; local-only запрет и отдельный AI grant.
- [x] Проверены network/CAS model и отдельные lifecycle/recovery model scenarios.
- [ ] #14: реализовать versioned schemas + Rust/Python/TS fixtures/validators, cross-language
  hash vectors и adapters. Это первый implementation шаг; design больше не нужно придумывать.
- [ ] #44: завершить audit Cloud mapping/reuse; blocking gate для принятия legacy adapters
  #14, но независимую schema/fixtures часть #14 можно начать по отдельному поручению.
- [ ] #43: auth contract/device capabilities; блокирует #50, не schema работу #14.

## MUST before internal testing

- [ ] #50 owner-bound devices, incarnation/leases/revoke, account gates/epochs и recent reauth.
- [ ] #51 CAS/head/feed/receipt transaction, immutable snapshots, generation, cursor floors,
  bounded history, receipt expiry; valid token другого аккаунта не раскрывает ID/bytes.
- [ ] #52 streaming32MiB/quotas, hash/MIME, session expiry, reference-safe GC, download auth.
- [ ] #15 durable journal/checkpoints отдельно от rebuildable index, real fsync/rename/DB
  fault injection; unknown outcomes/quarantine, disk full и missing source handling.
- [ ] Desktop #11 recovery defect исправлен до integration с реальными vaults.
- [ ] #16 UI consent/pause/Trash/conflict/erase/progress, recovery export/discard.
- [ ] Web legacy CRUD/auto-AI paths fenced от sync dataset; shared write boundary.
- [ ] Тесты stale/year-old devices, clone, expired receipt, GC, rollback, missing ledger,
  delayed deny/ack, erase во время upload/snapshot, read/write unknown future schema.

## MUST before private beta

- [ ] Restore drill с independent erase/revoke ledger и новым generation; проверить
  RPO/RTO и отдельно acknowledged writes, не только наличие backup-файла.
- [ ] Проверены quotas и backpressure без потери pending/conflicts; 1k/10k/100k benchmarks
  для stress envelope (quota V1 ниже), O(K) incremental apply, долгий offline/reconnect.
- [ ] Encryption at rest + key access controls для DB/files/backups, TLS, секреты ОС;
  no-content logs14d, actionable diagnostics/alerts и проверка redaction.
- [ ] Проверены реальные30/90-day boundary transitions с injected clock, включая ack
  без прогресса/paused connected devices и invalidated snapshot responses.
- [ ] User walkthrough: два устройства + Web, on-demand originals, erase/Trash/restore
  понятны без transport jargon; consent UX не включает старые local-only записи.
- [ ] Deploy подтверждает backup expiry≤31d, active erase≤24h и retention/ledger35d.

## MUST before public beta

- [ ] Независимый security review auth/ownership/files/replay/restore; устранены blockers.
- [ ] Реальные наблюдения private beta подтверждают отсутствие silent loss и stuck queues.
- [ ] Публичные privacy/retention/export/account deletion тексты соответствуют инфраструктуре;
  E2EE и physical secure erase не обещаются без их реализации.
- [ ] Проверены rollout/rollback при разных client versions; read-only fallback/export;
  SLO, incident/recovery runbook и support diagnostics с согласием пользователя.

## LATER

Multipart/byte-range resume для >32MiB, доказанный three-way field merge, mobile UI,
plugins, E2EE/key recovery, richer history/restore-in-place. Это отдельные решения после
измеренного спроса, не причины откладывать простой безопасный V1.
