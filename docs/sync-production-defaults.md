# Vemi Sync V1: принятые product/system defaults

Status: **Accepted**, 2026-10-03, по поручению Богдана в desktop #12 / PR #17.
Это архитектурный контракт для будущей реализации, а не заявление о готовом sync.
ADR-0005 и ADR-0009–0015 приняты; остальные audit ADR остаются Proposed.
Нормативные решения этого документа уточняют прежнюю Proposed спецификацию.

## Объяснение пользователю за 30 секунд

Vemi хранит ваши материалы на устройстве. Sync и облачный AI изначально выключены.
Если вы подключите Vemi Cloud и разрешите синхронизацию, выбранные материалы появятся
на других подключённых устройствах и в Web. Облачный AI включается отдельно.
Материал «Только на устройстве» не отправляется ни на sync, ни на AI. Пауза не удаляет
облачную копию; для её удаления есть отдельная команда с подтверждением.
Ранее переданные данные нельзя сделать «никогда не отправлявшимися» задним числом.

## Consent: четыре уровня, два основных переключателя

1. **Аккаунт:** Cloud service enabled = OFF, Sync new Materials = OFF,
   Cloud AI new Materials = OFF. Вход в аккаунт не включает ни один из них.
   Cloud connection отдельно объясняет, что сервер видит разрешённый контент (E2EE нет).
2. **Устройство:** подключение cloud library требует отдельного согласия, регистрации
   device и получения актуального policy epoch. Только нужные device capabilities:
   read, write, AI. Отзыв device снимает все capabilities на сервере.
3. **Material на этом устройстве:** независимые syncAllowed/cloudAiAllowed, оба false
   при обычном capture. Явно выбранные account defaults копируются только в НОВЫЕ captures
   на подключённом устройстве. Изменение default не публикует старую библиотеку автоматически.
4. **Операция:** проверяем account gate, device capability, local override и все epochs
   непосредственно перед передачей, серверным commit и AI worker execution.

В UI у Material два разрешения, а «Только на устройстве» — понятный shortcut/override,
выключающий оба. Комбинация sync=false/AI=true называется «Без синхронизации, AI разрешён»,
а не local-only: явный AI запрос вправе передать body и opaque ID, но не создаёт sync copy.
AI-only запрос не попадает в постоянный Material store/feed; временный input/result удаляется
не позднее 24 часов, не используется для обучения и не логируется. Выключение AI отменяет
новые/ожидающие операции; выполненную внешнюю обработку нельзя отозвать задним числом.

Per-device Material grants не наследуются из полученного envelope. «Подключить библиотеку»
может явно включить sync для показанного набора уже cloud-visible Materials одним действием;
AI остаётся OFF. Без этого snapshot import — одноразовая локальная read-only копия,
не подписка на дальнейшие обновления. Нельзя подменять ею существующий local-only Material.
Новые remote записи автоматически подключаются только в явно выбранном режиме
«Синхронизировать cloud library на этом устройстве». Это локальное согласие пользователя,
не доверие полю чужого envelope; harness базового simulator выдаёт такие grants отдельно.

Account defaults и account permission fences — разные вещи: выключение default не отзывает
прежние grants. В настройках есть отдельные «Остановить Sync на всех устройствах» и
«Запретить облачный AI везде»: account epoch увеличивается, сервер закрывает соответствующий
gate, старые grants/jobs/sessions больше не действуют. Повторное включение требует явного
подтверждения и новых grants; старые offline устройства не могут отменить account deny.
В V1 нет автоматического фонового AI даже при grant: разрешение допускает явный запрос.

## Pause / OFF и erase

Обычный переключатель «Sync на этом устройстве» = pause: прекращает новые content uploads,
downloads и retries этого устройства, сохраняет Markdown/originals/неподтверждённую работу.
Уже отправленный запрос может успеть commit; UI показывает «Останавливается» до deny receipt.
Unsent intent можно coalesce/cancel только если bytes остаются в source/recovery.
Sent immutable payload/ID не удаляется, пока outcome неизвестен. Receipt lookup после pause
возвращает только outcome/revision/hash, не remote body. Resume сначала делает snapshot/head
refresh и reconciliation; старый payload не получает новый epoch автоматически.
Cloud Materials, originals, lexical index и другие consenting devices сохраняются.
AI grant независим: пауза Sync не отменяет явно разрешённый AI. Per-Material «Только на
устройстве» выключает оба; уже загруженная копия остаётся до отдельного erase.

| Команда | Немедленный эффект | Данные/подтверждение |
|---|---|---|
| Пауза на устройстве | Device content gate OFF; deny fencing | Без удаления и destructive confirmation; banner о сохранённой cloud copy |
| Удалить Material из Cloud | Account-wide deny для этого ID, cancel jobs/sessions, invalidate snapshots/receipts with content, content-free erase marker | Подтверждение с объяснением Web/peer effects; local source сохраняется; undo/grace отсутствует |
| Отключить устройство | Revoke credential/incarnation; invalidate tokens, jobs, sessions, snapshot tokens | Подтверждение имени устройства; данные аккаунта сохраняются; уже скачанные bytes удалить удалённо нельзя |
| Удалить все данные Cloud | Account epoch/history generation rotate; stop sync/AI везде; все cloud copies скрываются сразу | Recent reauth, подтверждение фразы, предложение export; локальные копии сохраняются; undo/grace отсутствует |
| Удалить аккаунт | Reauth, revoke всех credentials, login disabled, как erase-all | Отдельное финальное подтверждение, срока отмены после него нет |

Cloud erase запрещает новые reads/writes/AI сразу после durable fence receipt. Уже выданные
bytes и скачанные peer copies не отзываются. V1 download идёт через проверяющий auth proxy,
а не долгоживущую публичную ссылку. Активные payloads (включая journal/snapshot/conflict
responses, индексы, AI outputs) удаляются в течение 24h; UI различает «доступ закрыт» и
«очистка завершена». Старые snapshot tokens отзываются до подтверждения fence.
Peers получают metadata-only control event: сохранить локальную копию приватно, detach её
publication, остановить очереди; не удалить локальные пользовательские bytes. Stale devices
обязаны bootstrap; отсутствие прежнего ID в snapshot не является разрешением создать его.
Повторная публикация после erase — явная команда «Создать и отправить новую копию», новый
Material UUID и change ID; provenance остаётся локально, старые packets не переигрываются.

## Delete, Trash и restore

V1 имеет Trash на 30 дней. Обычный Delete local-only/paused Material меняет local tombstone,
сохраняет source/originals и явно говорит, что cloud copy не удалена. При включённом sync
Delete отправляет tombstone по CAS: другие consenting peers помещают материал в Trash.
Пауза A не останавливает B; если tombstone уже committed, B вправе получить его по своему grant.
При edit/delete конфликте обе пользовательские версии сохраняются, delete-wins отсутствует.
Restore из Trash в V1 создаёт НОВЫЙ Material UUID (ссылка на source только локально),
пользовательские bytes/confirmed Memory сохраняются, derived IDs регенерируются с новым
source_material_id. Grants новой копии по умолчанию false. In-place resurrection не входит V1.

После 30 дней Trash content/source/unreferenced originals можно удалить локально по объявленной
политике и в Cloud; unresolved recovery candidates и их original refs сначала проверяются.
«Удалить навсегда» требует отдельного подтверждения, пропускает Trash content retention,
но не anti-replay fencing/tombstone. Cloud erase не обещает одновременно стереть peer vaults.
Пользователь может экспортировать Trash до expiry; offline client очищает только при следующем
запуске и лишь при надёжном возрасте/состоянии (сомнение — сохранить, предупредить).

## Retention и GC: правила реализации

Все server сроки считаются по server commit time; client wall clock не решает конфликты.

| Объект | V1 срок / ограничение | Условие удаления |
|---|---|---|
| Live cloud Material + referenced original | Пока live / хватает согласованной quota | Не cache; потеря blob = repair, не tombstone |
| Обычный Trash content/original | 30 суток от delete commit | Нет live/recovery reference; purge intent может ускорить content cleanup |
| Content-free tombstone | 90 суток minimum | GC barrier ниже; payload уже удалён к дню 30 |
| Account change journal payload | 30 суток, максимум 1 GiB или 100k events на account | Более ранний предел → advance floor, forced snapshot, а не скрытое пропускание |
| Server terminal receipts | 90 суток; максимум 100k, после ack можно hash/revision-only | Перед early eviction/expiry rotate write generation; outcome неизвестен → reconcile, не replay как новый |
| Snapshot token | 15 минут | Immutable pages в одном generation; expiry → restart, без partial apply |
| File upload session/temp bytes | 24 часа; не более 2 одновременных / device | Abort/expiry, cleanup не позднее следующих 24h; erase удаляет sooner |
| Unreferenced complete blobs | 24 часа quarantine | Reference/lease recheck в GC transaction; Trash держит reference 30 дней |
| Local sent outbox + unresolved conflicts | Без автоматического удаления по возрасту, max 10k entries / 1 GiB metadata+candidates | Только durable terminal resolution или явный export/discard; quota → pause sync, не удалить работу |
| Local ack receipts / resolved candidates | 30 суток | После durable source/checkpoint и без reference от pending work |
| Revoked device metadata | 90 суток, minimal audit fields | Device UUID никогда не регистрировать повторно; unknown devices denied; fresh install = new UUID |
| Safe diagnostics | 14 суток | Без пользовательского content/paths/tokens |
| Backups с deleted content | Ротация максимум 30 суток | Active purge ≤24h → disappearance из доступных backup ≤31 суток от erase request |

Account quotas V1: 10k live+Trash Materials и 5 GiB originals, enforced reservations и
actionable quota errors; настройки обслуживания могут уменьшаться только с read-only warning,
не с silent deletion. Нет ожидания unlimited storage. Local recovery quota не удаляет source;
вместо превышения прекращает sync/apply, предлагает export/resolve. Originals не дублируются
в journal, durable references удерживают их до resolution. Временно требуется место для
старой и новой версии; insufficient disk запрещает commit/apply до удаления чего-либо.
Неограниченная по времени unresolved работа — ограниченный по объёму pending state, не вечная
история всех изменений. Индекс SQLite можно перестроить; sync-state/recovery нельзя выбрасывать.

### Device lifecycle и безопасная compaction

- Active: есть успешный durable sync checkpoint не старше 30 суток.
- Inactive: 30–89 суток без checkpoint. Heartbeat/login не продлевает retention lease.
- Stale: ≥90 суток или cursor ниже floor. Старый write session fenced; сначала snapshot.
- Revoked: немедленный запрет reads/writes/AI; bootstrap требует новой регистрации после login.
Неделя offline обычно догоняется по feed; месяц — snapshot при expired cursor; полгода/годы —
stale, новый session incarnation и snapshot. Никакого бессрочного удержания журнала из-за ноутбука.
Device UUID выделяет сервер при account-authenticated registration; local installation UUID
отдельный. После удаления revoked metadata нельзя попросить повторно выдать старый device ID.
Новый credential/incarnation не наследует старые grants без подтверждения.

Tombstone GC выполняется account transaction: возраст ≥90 дней; каждый non-revoked device
либо durable ack >= delete sequence, либо его write session fenced как stale (включая
подключённый paused client, не подтвердивший delete). Затем rotate account **history_generation**,
invalidate ВСЕ ранее выданные mutation sessions, snapshots, file/AI jobs; после этого убрать
tombstone/старые receipts и advance cursor floor. Account generation — новый opaque random ID,
а не rollback-able timestamp; не сбрасывать при restore. Current live heads сохраняют revisions.
Это более дорогой редкий snapshot после GC, выбранный вместо perpetual deleted-ID database.

Каждый content/control request, receipt и snapshot связан с generation + device incarnation.
Old generation rejects до lookup missing Material/base=0; повтор старого delete/create не
становится новым create после GC. Для нового session нужен полный snapshot barrier с
watermark и durable checkpoint. Старые queued candidates сохраняются в recovery, не получают
новые ID/base/epoch автоматически. Для previously published ID, отсутствующего в snapshot,
допустимы только local recovery/export или явная новая копия с новым UUID. Base=0 — только
первое явное publish никогда не опубликованного Material с доказанной локальной provenance.
Если journal/provenance потерян, ничего не публикуется автоматически. Generation fences
защищают от stale/replayed clients; владелец с новыми действующими полномочиями всё ещё может
сознательно импортировать копию своих данных. Это не remote DRM.

## Recovery и server rollback

Отдельный durable `.sync-state/journal.sqlite` (transactions/WAL, full synchronous durability)
и recovery blobs/references; disposable search SQLite живёт отдельно. Это выбранный layout
для #15, не новая миграция в этом PR. Backup включает Markdown, originals и sync-state;
credentials не восстанавливаются из backup. Apply plan журналируется до filesystem rename,
fsync файла/каталога и checkpoint; resume завершается/откатывается идемпотентно. Cursor ack
только после durable source/candidate/apply checkpoint. На Windows реализация и fault tests
обязаны подтвердить используемые flush/rename гарантии.

После утери journal, клонирования или restore старого vault: новый device/incarnation,
quarantine неизвестных intents, snapshot, compare hashes/revisions без overwrite dirty source.
После server rollback: endpoint закрыт до нового generation и replay независимого erase/revoke
ledger. Ledger хранится вне восстанавливаемой DB snapshot, minimal IDs/fences на 35 дней
(дольше backup horizon), без body. При утере ledger сервис fail-closed до восстановления,
старый backup нельзя просто опубликовать. Клиент сохраняет наблюдённые revisions/receipts;
remote revision ниже известной → recovery warning, не rewind. ACK означает durable transaction
в настроенном storage; backup restore не гарантирует нулевой RPO. Private beta требует
restore drill, документированный RPO/RTO и проверку восстановления подтверждённых данных.

## Conflict и failure UX

V1 использует whole-Material CAS. Автоматически можно объединять только побайтово одинаковые
canonical версии/повторный intent без нового изменения; disjoint metadata/tags, arbitrary
Markdown, confirmed Memory, deletion и originals автоматически не объединяются. Трёхсторонний
field merge возможен позже с сохранённым base и отдельными remove/add semantics.
При конфликте: «Этот материал был изменён на другом устройстве»; показать обе версии,
«Сравнить», «Сохранить мою», «Использовать другую», «Сохранить обе». Любая запись — новый change
ID и latest base; очередная гонка снова конфликт, без force overwrite. Даже при выборе другой
версии rejected candidate остаётся resolved recovery 30 дней. Tombstone восстанавливается
новой копией. Recovery UI показывает pending/resolved, размер и export/discard; удаления
unresolved по таймеру нет. Conflict store не отправляется в Cloud без отдельного выбора.

| Состояние | Что видно / действие |
|---|---|
| Synced | Последние metadata и необходимые originals подтверждены durable receipts |
| Syncing | Передача/ожидание подтверждения; прогресс файла отдельно |
| Offline | Локальная работа сохранена, повтор после появления сети с backoff/jitter |
| Paused | Cloud copy сохранена; resume начинает reconciliation |
| Conflict | Две сохранённые версии; сравнить/выбрать/сохранить обе |
| Failed | Конкретное действие: файл >32 MiB, нехватка места, повреждение, login, обновить клиент |
| Local only | Никогда не shared и оба grants OFF; при прежней передаче отдельная пометка cloud copy exists |

Synced нельзя показывать при missing original, unresolved conflict или pending deny/erase.
При повреждении local source не очищать старый snapshot (существующая desktop #11 остаётся gate).

## Files, devices и Web

V1 original limit **32 MiB = 33,554,432 bytes** inclusive, 0-byte file допустим. Whole-file PUT
streaming, retry from byte 0, максимум 2 uploads/device; session TTL 24h, repeated init replay-safe.
Не буферизовать весь request в RAM. Больше лимита: оставить local Material, показать ошибку,
не обрезать файл/descriptor. Multipart/resumable переносится в V2 capability после измерений
реальных больших файлов; descriptor.version/transfer capabilities позволяют добавить его
без смены logical Material ID. Отдельно ограничить total HTTP bytes и canonical envelope 2 MiB;
batch максимум 50/2 MiB, pull максимум 100/2 MiB. Не делить один canonical object между pages.
SHA-256/size проверять при commit и download; no path trust, имя только display, MIME untrusted:
проверка сигнатуры/несоответствия → quarantine, неизвестное → octet-stream attachment.
Не исполнять uploads; sandbox preview, nosniff, Content-Disposition attachment для raw bytes.
Dedup только в аккаунте, по hash+size после ownership/reference checks; никогда cross-account
existence oracle. GC проверяет все live/Trash/recovery references, hash не даёт права доступа.

Новое устройство: login → register → explicit cloud connection/library selection → paged
snapshot → durable checkpoint → feed. Metadata download сразу; originals **on demand**,
«Доступно офлайн» явно pins/downloads. Clean downloaded cache можно evict только если remote
durability подтверждена и нет pending/edit/recovery refs; captured originals не cache.
Mobile использует те же semantics/contracts; background suspension считается offline/crash.
Web показывает только cloud данные. Web capture по своей природе передаёт данные в Cloud,
это объясняется перед вводом; local-only там недоступен, AI по умолчанию OFF.
Будущий Web editor использует тот же CAS/consent/erase boundary; текущий REST hard-delete и
auto-AI/indexing нельзя направлять в sync dataset без adapters/gates. Web sessions имеют
server-side device identity, ограниченную lease, CSRF и те же generation fences.

## Security, diagnostics, version evolution

Сервер выводит owner/device из credential, проверяет active incarnation, account/device/
Material grants и generation для каждого read/write/control/file/AI вызова. Чужой известный
Material ID/hash не раскрывает existence; owner_id из body не принимается. Account destructive
controls требуют recent reauth ≤5 минут; обычного stolen sync token недостаточно для erase-all,
account/device management. Stolen действующий token всё же имеет права своего device до revoke;
не обещать невозможность доступа до отзыва. PKCE/token lifetimes остаются в backend #43.

Диагностика: random request ID, machine error code, attempts/duration/byte counts, application
version, keyed account/device correlation с ротацией ключа 14 дней. Без body/confirmed memory,
filenames, paths, full cursors, hashes содержимого и credentials. Local-only IDs не включаются
в telemetry. Export diagnostics по согласию, локальный preview; 14 дней retention.
Метрики: age oldest pending, repeated failure count, cursor_expired, schema/hash/permission
rejections; retryable vs user-action errors. Не считать 200/healthy процесс доказательством sync.

V1 canonical mutation fields строгие, неизвестные поля reject. Опциональные READ operational
fields вне canonical hash можно добавлять и игнорировать. Новый canonical field — negotiated
capability/schema version; старый клиент read-only для unsupported record, хранит lossless
opaque bytes отдельно, не пересериализует с потерей полей. Поддержка предыдущего canonical
major минимум 180 дней после нового stable release; security emergency может потребовать
обновления раньше, с экспортом/local access. Min-write-version применяется только при реальной
несовместимости/уязвимости, не при каждом новом поле. Migration #14 fixtures покрывают Cloud
kind mapping, confirmed state, Unicode/hash, birth provenance, epochs, local/server revisions.
Cloud records с отсутствующими canonical полями не входят в sync без явной non-lossy migration.

## Источники и предел доказательства

Сроки и quotas выше — выбранные defaults Vemi, не общепринятый стандарт.
Ориентиры: [RFC 9110, conditional requests](https://www.rfc-editor.org/rfc/rfc9110.html#name-if-match)
для защиты от lost update; [Microsoft Graph delta](https://learn.microsoft.com/en-us/graph/delta-query-overview)
для expiry tokens/full enumeration; [CouchDB conflict model](https://docs.couchdb.org/en/stable/replication/conflicts.html)
для явного сохранения конкурирующих revisions и отличия tombstone от purge.
Мы не копируем их storage/UX и не заявляем формальное доказательство.
Базовый simulator проверяет CAS/сеть; отдельная lifecycle model проверяет логические barriers.
Реальные transactions, disk recovery, auth и backup erasure проверяются в production задачах.
