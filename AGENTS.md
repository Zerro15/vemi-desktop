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
