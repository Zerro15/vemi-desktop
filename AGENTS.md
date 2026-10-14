# vemi-desktop: правила сервиса

- Desktop — local-first. Rust отвечает за local core/native, React/TypeScript — за UI.
- SQLite хранит metadata/index/state; оригиналы — обычные локальные файлы.
- FastAPI остаётся cloud server; PostgreSQL доступен только серверу. Rust не заменяет FastAPI.
- Central entity — Material; domain/contract согласовываются в Issue до реализации.
- Не отправлять local-only материалы в облако. Sync/cloud AI требуют явного разрешения.
- Mock или local inference не подтверждает production quality без модели и измерений.
- `human-task` не выполнять целиком без прямого поручения Богдана; label не является поручением.
- `import/grisha-m0` — неизменяемый источник M0. Не редактировать, не удалять, не squash и не merge целиком в main.
- Обычные ветки — от main; PR на русском, с Issue, проверками и сохранением authorship.
- Не использовать force push, reset --hard или git clean; не коммитить секреты.
- Сначала Issue и нужные символы; docs — в architecture.md и CONTRIBUTING.md, не дублировать их здесь.
- По умолчанию один агент; до двух независимых read-only Explorer/Reviewer, Luna Low, без вложенной делегации.
- Docs проверять по формату; cargo/UI CI подключать только с соответствующим кодом.

## Git identity и AI
- Перед commit соблюдать раздел «Авторство и AI-инструменты» из CONTRIBUTING.md.
- AI не становится автором commit и не добавляет AI co-author/generated-by trailers.
- Для сессии Богдана проверять repo-local identity: `Bogdan <115889923+Zerro15@users.noreply.github.com>`.
- Для любого другого участника сохранять его собственную identity; не выдавать его работу за Богдана и наоборот.
- Bot-native review/comment/check не маскировать под человека; для commit предпочитать normal git push от human identity.

