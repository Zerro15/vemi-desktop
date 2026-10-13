# Nearby: durable transfer identity and recovery

Статус: design decision для Draft PR; production storage не изменён. Решение и альтернативы: [ADR](adr/nearby-001-durable-transfer-journal.md). Synthetic evidence: [crash simulation](../experiments/nearby-pairing-poc/receipt_crash_simulation.py). Это локальная передача text/url после явного принятия пользователем, без global exactly-once promise.

## Термины и границы

| Термин | Значение |
| --- | --- |
| User acceptance | Пользователь разрешил конкретный semantic payload. Получение HTTP request не означает разрешение записать Material. |
| At-least-once retry | Android может повторять тот же K с новым transport nonce; не гарантирует доставку при недоступном Desktop. |
| Received/pending acknowledgement | Только очередь в памяти. Не подтверждает сохранение, не позволяет Android забыть исходный transfer. |
| Saved acknowledgement | Ответ с устойчивым Material ID после source publication, canonical journal completion и требуемых durability barriers. Потеря ответа допустима; повтор возвращает тот же результат. |
| At-most-once canonical Material creation per K | За K закрепляется не более одного логического Material ID. Повтор не выделяет другой ID, не перезаписывает edited body и не восстанавливает удалённый source автоматически. Это не число filesystem write syscalls. |
| Process-crash durability | После аварийного завершения процесса ОС и filesystem остаются работающими; recovery восстанавливает binding/результат либо останавливается с `recovery_required`. |
| Power-loss durability | Сохранность данных при отключении питания/сбое ОС и storage stack. Требует отдельно проверенных flush/order barriers; rename этого не доказывает. |

Гарантии scoped: один dataset generation, один authenticated sender identity и сохраняемая canonical history. Восстановление старого backup, полная потеря canonical evidence или смена identity не дают глобальной истории всех отправок.

## Почему текущий capture недостаточен

`App::capture` сначала вызывает repository capture, затем local analysis. Ошибка analysis/записи derived state может прийти после успешной записи Material. `Vault::save` пишет canonical source, затем SQLite index/audit. Его ошибка после rename также не доказывает, что source отсутствует. Каждый новый обычный capture генерирует новый ID.

Поэтому конструкция `capture(payload); save_receipt(K, returned_id)` имеет окно дубля. In-memory Map исчезает при restart; SQLite-only receipt исчезает при rebuild и не участвует в filesystem commit. Transport replay nonce и долговечный receipt — разные объекты; TTL первого нельзя использовать для удаления второго.

## Инварианты выбора

1. **Binding before publication:** прежде чем запись source возможна, canonical evidence долговечно закрепляет K за одним storage-generated Material ID и исходным digest.
2. **No rebinding:** после reservation K никогда не получает новый ID; отсутствие source означает recovery, а не новый capture.
3. **Immutable semantic evidence:** digest исходной принятой передачи не зависит от JSON formatting, последующих Notes edits, metadata changes или анализа.
4. **Reconstructible projection:** SQLite можно полностью удалить; journal + validated Markdown должны восстановить bindings без выдумывания новой истории.
5. **Serialization:** проверка K, reservation, публикация и completion находятся под одним in-process mutex и lifetime Vault writer lock. Второй процесс не открывает Vault для записи.
6. **Fail closed:** повреждённый/неполный journal, потерянный подтверждённый source или неоднозначный PREPARED source не превращаются в разрешение создать второй Material.
7. **History survives lifecycle:** soft delete, revoke и re-pair не удаляют transfer binding; restore меняет active generation до включения receiver.

## Выбор: B, canonical journal с заранее выделенным ID

Markdown остаётся source of truth для текущего Material content/state. Canonical journal — source of truth для факта user acceptance и binding transfer → Material ID. Он хранит исходный digest и planned source hash, но не второй редактируемый body. SQLite — производная проекция обоих.

Ключ `K = (receiverGeneration, authenticatedSenderIdentity, transferId)`. Sender identity выводится из аутентифицированного стабильного ключа, не из device name или pairing session. Переподключение меняет transport nonce, но не K. Receiver generation привязана к локальному dataset lifecycle, не к каждому запуску или pairing.

`digestVersion=1` задаёт однозначную сериализацию validated semantic request: тип text/url, исходный текст/URL и разрешённые sender metadata. JSON order/whitespace, transport headers, timestamp, nonce и сама подпись исключены. Не нормализовать Unicode/URL/пробелы без явного протокольного правила. Desktop preview edits могут изменить сохраняемый Material; digest продолжает описывать исходный sender request, а planned source hash — реально принятую финальную source serialization.

Journal содержит framed/checksummed chained records `PREPARED(K, digestVersion, digest, materialId, initialSourceHash, acceptance)` и `COMMITTED(K, materialId)`. Durable head фиксирует prefix count/hash. Он не хранит второй receipt: это свидетельство целостности/высоты журнала. Удаление полного suffix при сохранённом head должно обнаруживаться. Полная согласованная потеря/rollback log и head не обнаруживается без независимого surviving witness; это явная граница гарантии.

Никакого TTL удаления bindings. MVP не компактизирует journal и не вводит permanent purge. Поздняя compaction потребует сохранения всех K/ID/digests, tombstones и crash-safe checkpoint protocol с отдельным review.

## Порядок normal write

После user acceptance вызывается будущая typed `App::capture_transfer`, а не обычный `capture`. Network layer не получает право задавать arbitrary Material ID, path или писать файлы.

1. Проверить authenticated sender, active generation, semantic schema/digest и user acceptance; acquire Vault operation mutex. Lifetime exclusive writer lock уже удерживается владельцем Vault.
2. Проверить canonical journal/head и завершить recovery до решения о новом K. Для существующего K сравнить исходный digest: равный возвращает прежний результат/status; отличный даёт `transfer_id_conflict`. Нового acceptance prompt и анализа для уже сохранённой передачи нет.
3. Для нового K storage один раз создаёт ID и финальную validated initial Material serialization. Append PREPARED, flush/sync journal, publish и sync durable head. При неопределённом результате любого шага прекратить write path и перечитать evidence.
4. Только после этой barrier опубликовать source с зарезервированным ID через create-only/no-clobber primitive. Sync source и нужную цепочку parent directories; не заменять неизвестный существующий файл. Это несколько ordered writes, не единая filesystem transaction.
5. Append/sync COMMITTED и head. Обновить SQLite Material/FTS/receipt projection одной transaction. Index failure означает repair/recovery того же ID, никогда повтор ordinary capture.
6. Отправить saved acknowledgement. Возможный local analysis выполнить после durable acceptance как отдельную operation; его ошибка — warning/отдельный status. Она не отменяет receipt и не запускает повтор создания.

Saved response содержит K, стабильный ID и saved/deleted status; не обещает прежний mutable revision/body. Изменения source идут обычными Rust CAS operations.

## Crash recovery и неизвестный результат

Startup/rebuild читает journal/head полностью под writer lock, проверяет цепочку/unique K→ID и source identities, прежде чем receiver разрешает запись. SQLite uniqueness полезна как дополнительная проверка, но не является authoritative evidence.

| Оставшееся evidence | Recovery / retry |
| --- | --- |
| Нет PREPARED, нет нарушения head | Нормальный повтор может получить новый ID: source ещё не должен был публиковаться. |
| PREPARED, source отсутствует | `recovery_required`; reservation сохраняется. Автоматическое создание/новый ID запрещены: источник мог не публиковаться либо был потерян. Явное local resume/repair с тем же ID — отдельная операция и не скрытая network retry. |
| PREPARED, source соответствует ID и exact planned hash | Можно завершить COMMITTED и восстановить index/receipt для того же ID. |
| PREPARED, source изменён/повреждён | `recovery_required`; сохранить bytes для диагностики, не перезаписывать, не объявлять saved автоматически. |
| COMMITTED, valid source или soft-delete tombstone | Восстановить projection; повтор возвращает прежний ID/status, без повторного capture. |
| COMMITTED, source отсутствует/повреждён | `recovery_required`; не resurrect и не выделять новый ID. |
| Journal/head несовместимы, frame неполон, K/ID противоречат | Остановить Nearby writes; никакой silent truncation/reset journal. |

Ошибка записи/полный диск может возникнуть до или после публикации. Return value ошибки не выбирает branch recovery; используются canonical evidence и reread. При невозможности чтения результат остаётся unknown. Повтор COMMITTED отличается от transport replay: новый nonce разрешён при сохранении того же K.

## Все критические lifecycle сценарии

| Сценарий | Правило |
| --- | --- |
| Crash после source rename до SQLite/receipt completion | PREPARED уже durable; exact source hash позволяет завершить прежний ID. |
| Ошибка анализа после source save | Acceptance не отменяется; analysis отдельно. Обычный App::capture напрямую не используется. |
| Restart / полный SQLite rebuild | Проверить journal/head и sources; projection восстанавливается, IDs не назначаются заново. |
| Concurrent одинаковый K | Lookup+reservation под одним writer boundary; один binding. Второй процесс отвергается lifetime lock, запросы одного процесса сериализуются. |
| K с другим payload | Conflict по original semantic digest, независимо от текущего edited Material. |
| Notes/metadata edit, soft delete | Journal immutable; возврат прежнего ID, edited body не заменяется, deleted не resurrect. |
| Внешний редактор удалил transferOrigin | В B такого поля нет. Valid Material edit не стирает journal binding. Изменение source до COMMITTED даёт planned-hash conflict. Journal edits/удаление находятся вне поддерживаемого external editing; обнаружимая порча останавливает write. |
| Backup/restore | Под writer lock snapshot включает source, journal, head и generation; SQLite необязателен. Текущий backup этого не умеет и должен быть расширен до включения Nearby. |
| Rollback к старому snapshot | Restore создаёт fresh active generation до network enable. Android хранит старый K и получает stale-generation error; автоматически перепривязать старый transfer к новой generation нельзя. Нужен новый явный send. |
| Смена generation | Редкая explicit dataset lifecycle operation, не startup. Retained historical records сохраняются; old generation не принимается для нового write. |
| Revoke/re-pair | Auth проверяется до lookup/ответа. Revoke прекращает доступ, не удаляет journal. Same-key re-pair сохраняет sender identity; key rotation/новая identity не дают прежнюю глобальную гарантию без migration protocol. |
| Частичная потеря log или source | Head/hash chain обнаруживает обычную потерю prefix/suffix/frame; missing bound source вызывает recovery. Не восстанавливать binding из mutable body. |
| Согласованная потеря всех witnesses | Утраченные log+head+projection не позволяют отличить прошлый transfer от нового. Нельзя обещать at-most-once вне retention/integrity assumptions; восстановить проверенный snapshot с новой generation или остановить receiver. |

## A versus B и source compatibility

| Критерий | A: immutable provenance в Material | B: canonical journal + reserved ID |
| --- | --- | --- |
| Source of truth | Body и K/digest в одном source document | Body/state в Markdown; immutable transfer history отдельно в journal |
| Write order | Publish source+origin, затем derived receipt | Durable PREPARED+head → fixed-ID source → COMMITTED+head → projection |
| Recovery | Scan origin, detect duplicates, reconstruct receipt | Replay binding, validate exact PREPARED source, reconstruct projection |
| Backward compatibility | New Material field ломает `deny_unknown_fields`; нужен Material format upgrade/readers | Material v1 остаётся. Но journal capability требует Vault format upgrade и новых backup/doctor/recovery readers |
| External origin removal | Clean optional omission становится неотличимой от legacy Material. Required v2 provenance для Nearby всё равно требует surviving классификации его как Nearby | Удаление/редактирование Material fields не убирает K; потеря journal evidence остаётся явной границей |
| Duplicate protection | Хороша, пока every origin/tombstone сохраняется и mutation делает поле immutable | Binding предшествует source; repeated K никогда не выделяет другой ID |
| Storage cost | Проще co-publication, сложнее schema upgrade и защита provenance от strip | Больше writes, journal parsing/head/checkpoint, typed ID reservation, recovery, backup и retention |
| Partial loss | Missing origin без witness может молча забыть передачу | Source loss с retained binding fail-closed; потерю journal проверяют chain/head, полная loss обоих не решается |

Не добавлять поля к `---vemi-json` v1 без format review. Для B будущий новый reader поддерживает обычный Vault v1 без automatic rewrite, а Nearby-enabled dataset использует explicit opt-in Vault format/capability upgrade (предлагаемый `formatVersion=2`, `materialFormatVersion=1`). Старый reader отвергает format 2 до открытия/repair. Existing Materials массово не переписываются.

Upgrade должен подготовить journal/header/head под writer lock и только затем переключить manifest; никаких transfer writes до завершения. Downgrade old readers не поддерживается. Backup/restore/doctor должны знать format 2 и новый canonical set; restore старого v1 backup не наследует старый active receiver generation. Silent external folder rollback не равен supported restore и не имеет доказуемой rollback detection без non-rollback external witness.

## Durability limitations

Текущий Rust `atomic_write` syncs temp file, делает persist/rename и syncs parent directory только на Unix. Он не является filesystem CAS; некооперативный внешний writer может вмешаться. Новое создание Material directory также требует проверки persistence всей parent chain. Journal fsync, head replacement, source sync и directory sync — разные barriers.

Synthetic model использует POSIX `fsync`, loopback-like local filesystem paths и реальные child `os._exit` points. Эти тесты проверяют process-crash state machine при работающей ОС. Они не эмулируют reordered/lost writes storage controller, Windows API durability, NTFS power loss, disk-full partial failures или реальные Rust integration paths.

PoC использует `os.replace` в изолированном synthetic dataset под cooperative lock. Это не production create-only/CAS primitive и не защита от некооперативного external writer. Production no-clobber publication требует отдельной реализации и проверки.

До production saved acknowledgement нужны Windows native tests и отдельный review flush/rename/create-only поведения. Если поддерживаемый storage не даёт проверенной power-loss persistence, UX/protocol должны заявлять process-crash durability с ограничениями, а не guaranteed power-loss durability. Даже verified flush не защищает от аппаратуры, нарушающей её контракт.

## Synthetic test evidence и следующий PR

`python3 -B experiments/nearby-pairing-poc/receipt_crash_simulation.py -v` проверяет subprocess crashes before/after publication, pre-receipt/index gaps, complete SQLite removal, uncertain write outcome, semantic JSON ordering/conflict, eight competing processes, edit/delete, late analysis error model, corrupt/truncated evidence, PREPARED external change и current/old snapshot restore.

Reference-A test показывает clean provenance stripping. Отдельный negative-boundary test намеренно теряет весь journal+head и демонстрирует возможный duplicate: это доказательство границы, не обещание защиты от полной утраты history. Реального Android auth/revoke здесь нет; TLS PoC отдельно тестирует revoke in memory.

Первый implementation PR может определить typed protocol/result states, semantic digest test vectors и repository port contract без listener и writes в настоящий Vault. Следующий storage PR обязан реализовать versioned opt-in upgrade, canonical journal/head, ID reservation/create-only publish, fail-closed recovery, projection, backup/restore/doctor и immutable lifecycle policy. Native durability gate обязателен до shipping; новый receiver не запускается преждевременно.
