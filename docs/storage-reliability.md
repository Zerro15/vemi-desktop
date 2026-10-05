# Storage reliability: фактические гарантии

## Канонические данные

`materials/<uuid>/source.md` содержит весь Material: body, metadata (tags/category/project),
confirmed memory и её metadata/time, analysis (entities/relations/suggestions), confirmed
derived actions, policies, timestamps, revision, tombstone и placeholder sync state/etag.
JSON front matter ограничен вместе с body 4 MiB; Material validation выполняется до записи.
Бинарные данные находятся в `originals/<uuid>/source.<ext>`. Новые imports сохраняют
`original.sha256`; legacy originals без hash проверяются только на наличие/размер.

SQLite `materials.snapshot` — non-canonical копия для list/search и last-known recovery.
FTS — rebuildable copy текста/confirmed memory/metadata. `audit_log` — operational история,
`settings` — пока не используется приложением. При полном удалении SQLite текущие
канонические Materials, revisions, tombstones, memory/actions/analysis/policies восстанавливаются.
Audit history и last-known копия исчезнувшего source не восстанавливаются. Нет production
sync queues; будущий durable journal нельзя хранить только в rebuildable index.

## Safe reconcile и #11

Сначала scan/parse всех sources и сравнение с известными UUID, затем revision reconciliation,
затем транзакционное обновление изменившихся snapshots/FTS. Пропавший каталог/source,
permission/IO failure, malformed Markdown и missing original останавливают scan. Старые rows
сохраняются; файловое отсутствие не является удалением. Единственное подтверждённое удаление —
canonical `deletedAt`. Reindex заново строит FTS после успешного reconcile. Неизвестные файлы
и incomplete capture directories сохраняются. Автоматический destructive repair отсутствует.

## Durability

Source: temp в том же каталоге → write → file `sync_all` → atomic replace;
Unix дополнительно sync parent directory. SQLite WAL с `synchronous=FULL`, snapshot/FTS/audit
в одной transaction после source. Сбой до replace оставляет старый source; после replace
новый source восстанавливает index при следующем успешном scan. Ошибка после commit может
означать, что операция уже выполнена: читать актуальный Material перед retry.

Original import: bounded copy → сверка размера/hash с выбранным source → file sync →
persist без overwrite → hash sidecar → source → SQLite. Пользовательский input не удаляется.
Сбой может оставить orphan original или temp, но не успешный Material с partial original.

OS/power crash: best effort, зависит от filesystem/hardware/fsync semantics. На Windows
directory sync отсутствует; безусловной гарантии power-loss нет. Concurrent external OS editor
не участвует в lock; hostile local process/TOCTOU не покрывается isolation guarantee.

## Concurrency и ошибки

OS advisory `.vemi.lock` удерживается весь lifetime writer и автоматически освобождается
при завершении процесса. Второй Desktop/CLI writer отвергается. Один instance сериализует
операции mutex; CAS отвергает stale revision. Read-only diagnostics будут отдельным путём.
UI получает безопасный code + русский message, без SQL/stacktrace/absolute personal paths.
Malformed source сохраняется на месте; не переписывается из старого SQLite snapshot.

## Doctor и recovery

`vemi-dev --vault <path> doctor` — READ-ONLY, с OK/WARNING/ERROR и safe code/UUID.
`--json` выдаёт структурированный отчёт. Проверяются доступность directories, UUID/source
parse, original refs/hash/orphans, extra/temp files, SQLite schema/integrity/snapshots/FTS.
При непустом WAL doctor предупреждает и пропускает DB cross-check: без checkpoint нельзя
считать immutable DB актуальной. Закройте writer и повторите проверку. Диагностика не
создаёт Vault, lock, SQLite sidecars и не выполняет migrations.

`doctor --repair` требует exclusive writer lock; при malformed/missing known source,
original checksum error или future schema отказывается. Создаёт новый индекс отдельно,
валидирует sources, checkpoint/close, сохраняет прежние DB/WAL/SHM в `.recovery/<uuid>/`
и устанавливает новый cache. Не удаляет temp/orphans/unknown files и не выбирает conflict.
При прерывании recovery все canonical файлы и архив прежнего cache остаются доступными.
Если corrupt DB не читается, восстановить список утраченных source из неё не обещается;
сама старая DB сохранена для ручного анализа. Repair не является canonical backup.

## Масштаб и измерения

Синтетический release baseline с seed `1729` сохранён в
[`storage-benchmark-baseline.json`](storage-benchmark-baseline.json). Это WSL2/ext4 на
i5-1135G7, 16 GiB RAM; page cache не сбрасывался, поэтому cold open — повторное открытие
уже проиндексированного Vault, а не холодное чтение диска. На 10k полный reindex занимает
31.7 s, SQLite rebuild — 31.2 s; на 1k — 281 ms и 234 ms. Initial indexing synthetic 100k
не завершился за 30 минут (около 0.9 GiB canonical files, WAL около 297 MiB); 100k timing
не заявляется. 100k не является блокером Desktop Alpha; это отдельная scalability-задача
после product readiness. Для Alpha оценивается удобство обычного Vault, включая 10k
материалы на Windows.

Batch rebuild повторно использует подготовленные SQLite statements и загруженные snapshots.
Incremental reconcile отсутствует: на обычном открытии Vemi проверяет каждый source, чтобы
не пропускать ручные изменения Markdown. Mtime/size-only пропуск не включён, поскольку
он способен пропустить same-size edit с восстановленным timestamp. Поэтому открытие
существующего 10k Vault заняло около 0.53 s, но полный reindex/rebuild остаётся медленным.
Эти измерения — локальный baseline, не CI gate и не продуктовый SLA.

## Проверки

`cargo test --locked -p vemi-storage storage_recovery` и integration suite
`cargo test --locked -p vemi-storage --test storage_recovery`. Fault hooks compiled только
в unit tests: source write/temp/rename/commit, import copy/hash/move, scan/parse/apply/commit.
Это interruption/error simulation + reopen, не аппаратный power-cut test. Windows CI реально
проверяет readonly replacement, sharing lock и junction; Linux — symlink behavior.
