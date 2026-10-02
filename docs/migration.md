# Provenance M0 → Vemi

Источник Григория (`nedjik`): commit `065cee9fa0a898eef5a5d32a344386d9ba3ddf07`,
Author `rybin <overg2413@gmail.com>`, tree `e0e10a44b20c553037f70b661f7dc8de8c6b6a4f`.
Сохранён в `import/grisha-m0` без изменений. Адаптации в main оформляются обычными PR,
с attribution и Co-authored-by для перенесённых частей.

| Этап | Источник M0 | Адаптация |
| --- | --- | --- |
| Foundations | brain-core id/error/clock/ports/testkit | vemi-core, UTC clock, минимальные порты |
| Storage | brain-adapters storage/db/migrations | WAL/additive migrations/UnitOfWork/audit; новая Material schema и Markdown vault |
| App/CLI | brain-app ingest/review, brain-runtime, brain-cli | capture/confirm/reanalyze и local commands вместо candidate-first flow |
| Contract | brain-contract DTO/export-bindings | Material DTO, generated TS, explicit request/response/errors |
| UI | apps/desktop stub | новый React/Tauri shell, исходный stub не считается готовым UI |

Extraction/time parser/cascade, task/event repository schema и интеграционные планы
остаются в archive. Их перенос требует отдельной задачи; Noop не заявляет AI качество.
Реальные 69 baseline тестов, 63 новых Rust теста и native E2E записаны в
[foundation validation](foundation-validation.md).
