# Vault, source of truth и восстановление

Managed vault: `materials/<uuid>/source.md`, `originals/<uuid>/source.<extension>`,
`index.sqlite3`. Каждый Material, включая binary, имеет source.md: JSON metadata
в ограниченном front matter + свободный Markdown body. Text/URL body и confirmed
memory хранятся в .md; SQLite содержит производный индекс, FTS5, audit/state.
Binary originals — обычные файлы, не SQL BLOB. Исходный выбранный файл копируется,
не перемещается и не удаляется. UUID directory исключает filename collisions.

Markdown — канонический snapshot Material, включая revision/policy/tombstone.
После restart/reindex изменения body из файла обновляют FTS; metadata edit/import
валидируется. SQLite можно восстановить сканированием managed source.md; audit
history не восстановима из текущего snapshot, это явно operational data.
Malformed document/missing original/corrupt DB возвращают структурированную ошибку,
никакого молчаливого удаления или создания пустой замены.

Подтверждённые Task остаются `DerivedAction` внутри канонического Material. Поле
`status` отсутствует у старых действий и читается как `open`; `due` и статус меняются
через CAS revision исходного Material. SQLite snapshot не является источником задач:
список Tasks фильтрует подтверждённые actions после reconcile и может быть полностью
перестроен из Markdown. Ручное создание пишет source Material и подтверждённый action
одной canonical операцией. Первое сохранение `done` повышает `materialFormatVersion` до 2
до записи поля, поэтому старые версии Desktop безопасно откажутся открывать такой Vault;
новая версия читает и v1, и v2. Переоткрытие задач не понижает версию.
Vault без `vault.json` допускает чтение старых материалов, но изменение задачи на
`done` требует явной `migrate-format`: команда сначала создаёт проверенную резервную
копию и затем записывает маркер нужной версии. До миграции исходный Markdown остаётся неизменным.
Если при reconciliation найден уже сохранённый `done` под маркером v1, после полного
успешного scan маркер атомарно повышается до v2 без изменения source.md. При
отсутствующем маркере такой Vault не открывается до явной `migrate-format`; doctor
показывает ошибку несоответствия, а backup сохраняет согласованный маркер v2.

## Запись и crash recovery

Все операции одного vault сериализованы. Запись: проверка revision/размеров →
temporary file в том же directory → flush/fsync → atomic replace source.md →
SQLite transaction index/FTS/audit. Если DB commit не удался, файл остаётся truth;
reindex восстанавливает индекс. Политики/текст не переносятся из старой DB поверх файла.
FTS хранит нормализованный NFC текст (`ё/Ё` → `е/Е`); Markdown и SQLite snapshot
сохраняют исходное написание. При открытии старого Vault индекс FTS пересобирается
из проверенных source.md в одной SQLite-транзакции. Версия содержимого FTS
записывается в `settings`; авария до commit оставляет прежний индекс для повторной
попытки. Явный reindex и repair используют тот же источник данных.
Сбой до rename оставляет старый source.md. Незавершённые temp files не являются Materials.

## Границы доверия

UI не задаёт vault-relative paths для записи; Rust создаёт UUID paths. Import принимает
выбранный OS файл, только regular file, bounded size; filename не используется как path.
Reject traversal/absolute refs/Windows drive/UNC/colon/backslash, symlink/reparse points
в managed directories. Ссылки разрешаются внутри canonical vault, ошибки не содержат
абсолютных пользовательских путей. SQLite запросы параметризованы, FTS input quoted.
Vault не предназначен для конкурентного редактирования злонамеренным OS процессом;
защита от такого процесса требует OS isolation, не IPC проверки.

Soft delete сохраняет source/original и tombstone; purge/retention/restore UI — будущая
отдельная задача. Local-only не отправляется в telemetry, API, sync или AI service.
В foundation отсутствуют сетевые адаптеры и встроенные credentials.
