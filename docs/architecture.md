# Vemi Desktop: принятое направление

## Local-first и границы

Vemi Desktop — local-first. Пользовательские оригиналы прежде всего принадлежат
пользователю, хранятся на устройстве и не требуют cloud для базовой работы.

React/TypeScript отвечает за UI: формы, карточки, navigation и interaction state.
Tauri 2 соединяет UI с Rust local core/native. Rust отвечает за локальные операции,
storage и OS integration. SQLite используется для metadata/index/state; оригиналы
PDF/image/file остаются обычными локальными файлами. Большие бинарники не помещать в SQLite.

FastAPI остаётся Vemi Cloud server. PostgreSQL — только серверное хранилище;
Desktop никогда не подключается к нему напрямую. Rust не заменяет сервер FastAPI.
Будущий sync идёт через HTTPS API. Tauri commands — внутренний интерфейс приложения.

## Material-first

Центральная сущность — **Material**: исходный текст, URL, PDF, image или file.
Её metadata, ссылки на локальные файлы, идентичность, версии, timestamps и tombstones
предстоит согласовать с Гришей. Это принятое направление, а не готовая схема данных.

Task/Event/Note могут появиться позже как derived или AI-extracted entities, plugins
или features. Они не являются центральной моделью Vemi и не заменяют Material.

## Политики данных

У материала должна быть возможность будущей политики:

- `local_only` — данные остаются на устройстве;
- `sync` — пользователь разрешил синхронизацию через API;
- `cloud_ai_allowed` — пользователь отдельно разрешил облачную AI-обработку.

Названия и представление флагов можно уточнить в domain contract. Согласие на sync
не означает согласие на cloud AI. Не отправлять данные в облако молча; local-only
политика не обходится интеграциями, telemetry или AI-адаптерами.

## AI и интеграции

Контракт AI должен позволять Local AI и Cloud AI. Выбор runtime/model/package и
измерения качества согласовываются отдельно; локальная LLM не становится обязательной
только потому, что она упомянута в M0. Mock/inference без измерений не доказывает качество.
В этом каркасе нет реализации AI, sync, PKCE или Tauri.

Telegram, Google, relay, calendar/tasks, voice и advanced agents сохранены в import
виде кода/планов M0, но не входят в ближайший core MVP. Их не удалять из источника.

## Следующее согласование

Сначала определить Material и границы storage/sync/cloud AI, затем план переноса
reusable M0 и Rust ↔ React/Tauri contract. Cloud/native auth остаётся отдельным
будущим направлением backend #43/#47; существующий FastAPI API audit #44 сохраняется.
Local-first core не требует завершения cloud auth до согласования модели.
