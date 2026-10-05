# Desktop Alpha: продуктовый аудит

2026-10-04. Исходная версия main 0627db6 (PR #22).

## Проверено до изменений
Windows CI executable запущен на Windows с отдельным Vault. React/WebView2 → IPC → Rust, без mock backend. Capture текста/файла, поиск, metadata, memory, два рестарта, offline и сохранность оригинала прошли. Screenshots/evidence: локальная `.codex/audit/alpha-before/` корня workspace (данные synthetic).

## Подтверждённые проблемы
- Inbox использовал общий список, включая confirmed.
- UUID/revision, metadata, Noop и будущие неработающие permission controls в обычном UI.
- Нет закрытия карточки; она оставалась даже в настройках.
- Capture требовал отдельное название; сохранение файла очищало независимый текстовый черновик.
- Правки терялись при смене материала/restart; общее пустое состояние не подсказывало действие.
- Ошибки из structured IPC отображались напрямую.
- PDF/image сохраняются, но текст не извлекается; текущий поиск — по названию/тегам/заметке.
- GUI backup/health и installer отсутствуют.

## Первый этап (#23)
Понятные экраны, центральный capture, generated title, persistent app-local drafts,
SQL inbox filter до pagination, snippets/highlight, Ctrl+K, Escape/close, state messages,
подтверждение удаления/отбрасывания черновика. UI не предлагает пустой Noop и cloud controls.
Файл не очищает текстовый черновик. Ошибки отображаются по allowlist кодов.

Черновики хранятся только в локальном WebView storage, отдельно от канонических материалов;
они не включаются в backup Vault. Подтверждайте нужные изменения перед backup.
При ошибке записи черновика UI сообщает о необходимости скопировать текст.

## AI и границы
Проверены vemi-ai ModelManager/adapters и origin/main CURRENT_STATE: production inference
не реализован, package validation и mock не доказывают качество. Desktop runtime использует
NoopAnalysis. Поэтому сохранение, теги, память и FTS доступны без AI; semantic search не заявлен.
Frontend InboxView использует отдельный draft подтверждения; desktop сохраняет свои drafts локально.

## Приоритет
Alpha — обычный personal vault и ежедневные действия. 100k масштабирование и production sync
отложены; существующие sync задачи не удаляются. 1k/10k latency оценивается отдельно от 100k.
