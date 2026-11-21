# Ближайший Desktop roadmap

> Источник истины — [GitHub Issues](https://github.com/Zerro15/vemi-desktop/issues) и
> [Vemi Roadmap](https://github.com/users/Zerro15/projects/3). Статус ниже — на 2026-10-07.

## Готово

- [#1](https://github.com/Zerro15/vemi-desktop/issues/1): Material-first local-first domain — PR #5.
- [#2](https://github.com/Zerro15/vemi-desktop/issues/2): reusable M0 foundations/storage/app/CLI/contract — PR #6–#9.
- [#3](https://github.com/Zerro15/vemi-desktop/issues/3): Rust ↔ React/Tauri DTO и generated contract — PR #9.
- [#4](https://github.com/Zerro15/vemi-desktop/issues/4): Tauri 2 shell, Windows build и offline smoke.
- [#11](https://github.com/Zerro15/vemi-desktop/issues/11): защита восстановления Material при пропаже папки.
- [#12](https://github.com/Zerro15/vemi-desktop/issues/12): sync protocol и deterministic simulator — PR #17; ADR-0005, ADR-0009–0015.
- Desktop Alpha: [#23](https://github.com/Zerro15/vemi-desktop/issues/23) capture/входящие/память/черновики,
  [#25](https://github.com/Zerro15/vemi-desktop/issues/25) backup и storage check в настройках,
  [#26](https://github.com/Zerro15/vemi-desktop/issues/26) локальный поиск по тексту PDF,
  [#28](https://github.com/Zerro15/vemi-desktop/issues/28) Windows installer и Alpha packaging.

## Сейчас — открытые задачи

**Storage reliability**

- [#20](https://github.com/Zerro15/vemi-desktop/issues/20): read-only doctor, безопасное
  восстановление SQLite/FTS, canonical backup→restore→rebuild, версия Vault Format,
  измерения 1k/10k/100k.

**Sync — production отсутствует, design принят**

- [#14](https://github.com/Zerro15/vemi-desktop/issues/14): Material transport V1 —
  versioned сетевой формат и adapters; внутренние Rust/SQLite/Python модели остаются разными.
- [#15](https://github.com/Zerro15/vemi-desktop/issues/15): Desktop sync adapter и durable
  recovery journal.
- [#16](https://github.com/Zerro15/vemi-desktop/issues/16): explicit conflict recovery и
  permission UX.

Порядок: **#20 → #14 → #15 → #16**. Первый шаг sync — schema/fixtures часть #14 по принятому
контракту; adapter acceptance зависит от cloud audit (#44), auth contract (#43). Решения —
[docs/sync-production-defaults.md](sync-production-defaults.md), gates —
[docs/sync-production-readiness.md](sync-production-readiness.md).

## Dev-инфраструктура: локальный релей

Для тестов функций, которым нужен сервер, **без развёртывания** FastAPI/PostgreSQL добавляем
**`tools/local-relay`** — **dev-only** эмулятор серверных частей (не production, не попадает
в сборку приложения, везде помечен как mock):

- Telegram-доставка апдейтов клиенту тем же транспортом, что и реальный сервер (фикстуры);
- sync backend — Material transport V1, CAS/конфликты (для #14/#15/#16);
- cloud AI — `AnalysisProvider`-совместимые ответы с учётом `cloudAiAllowed`;
- auth/PKCE (`/me`, токены) — для #43;
- проверка `syncAllowed`/`cloudAiAllowed` как у сервера.

Нужен, чтобы прогонять «Telegram → Разбор», sync-конфликты и cloud-AI-запрос локально; не
заменяет real-store/network проверки из sync readiness.

## Позже / opt-in

Production sync hardening, cloud/native auth, cloud AI, mobile, updater, plugins — последующие
opt-in направления; их gates описаны в [sync production readiness](sync-production-readiness.md).

## Заморожено

Production Telegram-доставка/relay, Google integrations, voice и advanced agents — вне
ближайшей работы. (Локальный релей — dev-инструмент, см. выше.)

## Правила

- Состояние задач ведём в Issues/Project; десятки будущих Issues не заводим до согласования
  границ ближайшей работы.
- Import (grisha-m0) не является main/MVP.
- Наличие принятого design/simulator (PR #17) не означает, что sync реализован.
