# Material model (v1)

Material: UUIDv7, kind `text | url | pdf | image | file`, revision (целое >= 1),
createdAt/updatedAt (UTC RFC3339), deletedAt (optional tombstone), metadata,
source reference, analysis, confirmed memory, derived actions, policy, sync state.
Version conflict: любая мутация принимает expectedRevision; несовпадение → conflict.
Revision монотонна; удалённый Material не попадает в обычные list/search.

- Source: Markdown UTF-8 для text; URL и локальный Markdown body для url (без fetch);
  для binary — относительная ссылка на оригинал внутри vault. URL только http/https.
- Metadata: title, category, project, tags. Ограничения длины/числа тегов проверяет core.
- Analysis: summary, suggested metadata, entities/relations, suggested actions.
  Noop возвращает пустые предложения с честным provider label.
- Confirmed memory: текст и metadata, явно подтверждённые пользователем.
  Reanalysis обновляет только analysis; не трогает пользовательские правки и confirmed.
- Derived action: Task/Event/Note, title, stable id, source Material id;
  подтверждается пользователем. Сетевых Calendar/Tasks connector нет.
- Sync state: local/dirty/synced + optional remote etag. Это данные для будущего
  conflict handling; активного sync/сервера в foundation нет.

## Независимые разрешения

Policy содержит `syncAllowed` и `cloudAiAllowed`, оба false по умолчанию.
Оба false = local_only; sync true не разрешает AI, AI true не разрешает sync.
Ни одна установка флага сама не вызывает передачу. Запрос Cloud AI сначала проверяет
cloudAiAllowed, затем возвращает not_supported до появления реального адаптера.
Local analysis не требует cloud permission. Sync port проверяет syncAllowed.

## Примеры

Text: capture → source.md → inbox → user edits/confirm → memory → FTS search.
URL: capture URL + optional пользовательский текст → source.md; нет автоматического fetch.
PDF: copy selected original → originals/<UUID>/source.pdf → source.md со stable ref;
index metadata, содержимое PDF не извлекается в этой фазе.
Soft delete: tombstone persist, list/search скрывают; source/original сохранены,
никакого purge или удаления пользовательского исходного файла.
