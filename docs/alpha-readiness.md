# Готовность Desktop Alpha 0.1

Состояние текущего продуктового прохода. Это проверяемые условия, а не обещание готовности.

## Реализуется в #23
- [x] Без аккаунта; первый запуск объясняет local storage и capture.
- [x] Capture текста/ссылки/файла сразу сохраняет локально, без AI.
- [x] Inbox отделён от подтверждённой памяти; карточки содержат тип/дату/фрагмент.
- [x] Поиск слов/фраз, фрагменты и highlight; предел 100 результатов указан.
- [x] Черновики переживают навигацию/restart; ошибка записи сообщает об ограничении.
- [x] Понятные ошибки, empty/loading/success, keyboard Ctrl+K/Escape, labels/focus.
- [x] UUID/revision/Noop и будущие cloud controls убраны из пользовательского UI.
- [x] Production AI и semantic quality не заявляются: модель пока отсутствует.

## Требует завершения / доказательства
- [ ] Итоговый Windows native E2E на последнем commit и visual review.
- [ ] GUI backup и read-only storage check (#25).
- [ ] Повторяемый Windows installer; установка без Node/Rust/Build Tools.
- [ ] Поиск по тексту настоящего PDF (#26); сейчас только metadata.
- [ ] Измерение основных UI операций на 100/1k/10k на Windows.
- [ ] Чистая Windows установка и недельное dogfood.

100k масштабирование (#20), production sync (#14–#16), cloud auth, mobile, integrations,
plugin marketplace, updater, telemetry и сложный граф не блокируют Alpha этого прохода.

## Критерий решения
Alpha для общей раздачи требует проверки установки, сохранности, backup и нормального
ежедневного UX. Доступность preview build не означает, что все пункты выполнены.
Локальное dogfood возможно с явно обозначенными ограничениями и отдельной копией оригиналов.

См. [аудит](alpha-product-audit.md), [7 дней dogfood](alpha-dogfood.md).
