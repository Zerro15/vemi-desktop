# RFC: Vemi Nearby MVP

**Статус:** draft для архитектурной проверки; не разрешает production implementation.  
**Scope:** передать текст или ссылку с Android на Vemi Desktop в одной локальной сети.  
**Основные источники:** Vemi `App::capture(Capture)` и `MaterialRepository`; canonical Markdown остаётся source of truth, SQLite/FTS — производный индекс.

## 1. Продуктовая ценность

Nearby превращает короткую заметку или ссылку на телефоне в обычный Material на компьютере. Desktop сначала показывает входящее содержимое и только после явного действия пользователя сохраняет его во «Входящие». Это узкая точка входа в Vemi и продолжение локального capture flow, а не общий файловый сервер.

| Решение | Сильная сторона | Отличие/ограничение для Vemi |
| --- | --- | --- |
| KDE Connect | Широкий набор плагинов устройств, включая clipboard и уведомления; pairing и TLS-идентичность | Vemi MVP уже: только текст/ссылка, просмотр и сохранение как Material. Не реализуем чужой протокол или remote-control плагины. |
| LocalSend | Кроссплатформенная передача файлов по LAN, REST и HTTPS между native clients | Хороший пример локальной передачи. Документация браузерной загрузки отдельно указывает HTTP fallback, потому что браузеры отвергают self-signed certificates; это неприемлемый шаблон для доверенного pairing Vemi. |
| Apple Universal Clipboard | Почти незаметный copy/paste между близкими устройствами | Требует один Apple Account, Bluetooth, Wi-Fi и Handoff; рассчитан на непродолжительный clipboard transfer. Vemi будет явным, cross-vendor и сохранять в собственный Vault. |

Nearby не читает clipboard автоматически. Человек явно выбирает Share → Vemi Nearby и на Desktop явно принимает содержимое.

## 2. Архитектура MVP

### Выбор

**Windows Desktop receiver + native Android sender; локальная сеть; TLS с закреплёнными ключами; QR для bootstrap pairing; mDNS только для удобства обнаружения.** Сеть запускается только после явного включения Nearby в Desktop. Android приложение отправляет только по явному действию пользователя.

Публичная production-схема:

```text
Android Share target / Vemi app
    └─ явное действие «Отправить в Vemi»
       └─ TLS 1.3 + server pin + device proof
          └─ Windows Tauri Nearby receiver (выключен по умолчанию)
             └─ ограниченная очередь ожидания в памяти
                └─ пользователь: принять / отклонить
                   └─ существующий Rust App::capture(Capture::Text | Url)
                      └─ Markdown Material + SQLite/FTS через текущий Vault
```

После приёма создаётся обычный неподтверждённый Material, который появляется во «Входящие». При отклонении никакая запись в Vault не выполняется. Из протокола нельзя передать filesystem path или произвольные файлы.

Rust receiver должен зависеть от уже открытого application layer и вызывать `App::capture`; он не должен писать Markdown/SQLite самостоятельно, вызывать storage обходным путём или принимать команду напрямую от WebView. Новых schema и изменений Notes Editor не требуется. Действия/Tasks остаются частью обычного Material и сохраняются действующей логикой capture.

### Компоненты и выбор вариантов

| Вариант | Оценка |
| --- | --- |
| HTTP + QR | Отклонён для защищённого pairing. QR — bearer secret, а обычный HTTP не обеспечивает конфиденциальность, целостность, server identity или защиту от активного MITM в общей Wi-Fi сети. Короткий PIN не исправляет транспорт и может быть перебран. |
| HTTPS + QR | Подходит с native clients, если QR передаёт server public-key fingerprint и клиент строго его проверяет. Самоподписанный сертификат без pinning — не безопасный pairing. Публично доверенный сертификат на произвольном домашнем IP не является простым решением. |
| mDNS | Только discovery по локальному интерфейсу. Любой сосед может публиковать ложную запись; найденное устройство не становится доверенным. QR fallback остаётся доступным. |
| WebSocket / WSS | Канал для длительных двусторонних сессий, но сам по себе не добавляет аутентификацию или шифрование. MVP использует короткий HTTPS запрос; WebSocket можно оценить для дальнейших live updates. |
| Native Android | Рекомендуется: можно проверить сертификат приложения, хранить ключ в Android Keystore и использовать системный Share Sheet. Требует installable app и разрешение на локальную сеть. |
| Mobile web без установки | Не входит в защищённый MVP. Браузерный клиент не может надёжно закрепить произвольный самоподписанный сертификат из QR; если перейти на HTTP, злоумышленник в той же сети сможет читать/подменять bootstrap secret и payload. Web Share Target/Clipboard support также зависит от браузера и жеста пользователя. |

### Ограничения MVP

- Только UTF-8 text и `http`/`https` URL. Изображения, PDF и любые файлы не принимаются.
- Никакой cloud relay, account, telemetry, clipboard watcher, auto-sync или фонового чтения clipboard.
- Desktop receiver не включается при запуске приложения и не слушает публичный профиль Windows.
- Прототип в `experiments/nearby-pairing-poc/` использует только loopback, тестовые строки и временный сертификат; он не открывает настоящий Vault.

## 3. Поток данных

1. Пользователь включает «Разрешить Nearby» на Desktop. Только тогда receiver открывает listener на выбранном Private LAN интерфейсе. UI показывает адрес и одноразовый QR. Disable, выход из приложения, переход на Public network и смена сессии немедленно закрывают listener и незавершённые pairing sessions.
2. Android сканирует QR встроенной камерой Vemi. QR содержит версию протокола, IP/port, server certificate/public-key fingerprint, случайный 256-битный pairing secret, session ID и короткий expiry. QR не содержит Vault path, Material ID, паролей или payload.
3. Android открывает TLS 1.3 и проверяет pin из QR до отправки данных. Клиент доказывает владение новым device key. Пользователь сравнивает короткий transcript code на обоих экранах и подтверждает новый device на Desktop и Android.
4. Desktop сохраняет доверенную device identity. Позднее Android отправляет тип, ограниченные metadata и payload в аутентифицированном TLS запросе. Server проверяет размер, rate limits, content type, подпись/сертификат устройства, idempotency key и replay state.
5. Входящий item попадает в ограниченную временную очередь. Desktop показывает источник, заголовок и полный текст/URL. До нажатия «Сохранить во Входящие» canonical files не меняются.
6. «Сохранить» преобразует типизированный request в `Capture::Text` либо `Capture::Url` и вызывает `App::capture`. Ответ и Material ID связываются с transfer ID для безопасного повторного запроса. «Отклонить» уничтожает pending payload.

Если UI закрыт, receiver выключен, network permission/firewall не разрешены или Android не может подключиться, сообщение не считается доставленным. Отправитель показывает явную ошибку и может повторить действие вручную.

## 4. Pairing и протокол

### Ключи и транспорт

- Каждый Desktop installation создаёт ключ сервера; private key защищён Windows DPAPI для текущего пользователя, запись читается только процессом Vemi. В production отдельный review нужен для backup/rotation и multi-user Windows.
- Android генерирует per-installation device key в Android Keystore (hardware backing — по возможности, без обещания его доступности). Private key не экспортируется.
- Сессия использует TLS 1.3. Android проверяет точный fingerprint/pinned public key, переданный через QR; отключать certificate validation или принимать любой self-signed certificate запрещено.
- Desktop принимает только device identity, явно одобренную пользователем, затем проверяет client certificate/public-key proof при каждом запросе. Удаление устройства из списка немедленно отзывает его доступ.
- Для первичного pairing обе стороны показывают короткий authentication string, рассчитанный из обоих публичных ключей, server nonce и session ID. До совпадения и двух явных подтверждений доверие не сохраняется.
- QR token действует не более двух минут, используется один раз; максимум пять неудачных попыток на сессию. QR можно отменить. Повторное сканирование старого QR не создаёт новую пару.

### Discovery

mDNS публикует только случайный service instance ID, protocol version и доступный порт на Private интерфейсе. Публикация включается только вместе с receiver. mDNS данные недоверенные; автоматический pairing по discovery запрещён. QR/IP ручной ввод — fallback при блокировке multicast. Android 17 target apps должны обрабатывать runtime `ACCESS_LOCAL_NETWORK`; broad scan не запускается до объяснения и системного разрешения. Если доступен Android system-run mDNS picker, проверить, можно ли использовать его без broad permission.

### Ограничения протокола (начальные значения для проверяемого MVP)

- Максимум body 256 KiB, только UTF-8; URL до 8 KiB; title до 512 Unicode scalar values.
- До 4 соединений одновременно, read timeout 10 s, максимум 8 pending items и 5 отправок в минуту на устройство (burst 2). Точные значения могут быть снижены по измерениям.
- Разрешены только `text` и `url`; закрытый enum, строгий JSON schema, reject unknown fields, отсутствие файловых имен/путей и arbitrary metadata.
- Пер-device request nonce + timestamp + idempotency key; replay cache ограничен и очищается по TTL. Повтор успешного transfer ID возвращает ранее созданный результат, не создаёт duplicate Material.
- Ошибки не возвращают Vault paths, stack traces, material body или secrets. Pairing token не пишется в лог.

## 5. Threat model

### Защищаем

Локальные материалы и Vault; содержимое отправки; доверенные device identities; pairing secret; доступность Desktop receiver; правильность создания Material; отсутствие незапрошенного filesystem write.

### Противники и границы

- **Неизвестный участник общей/гостевой Wi-Fi сети:** может сканировать порты, подделывать mDNS, отправлять пакеты, пытаться перебрать pairing или занять очередь. Защита: сервис выключен по умолчанию, TLS + device auth, одноразовый QR secret, явное подтверждение, лимиты, Private profile/local-subnet firewall rule.
- **Активный MITM/rogue AP в той же сети:** может наблюдать/подменять multicast или трафик. mDNS не считается trust. Pinning из QR и transcript confirmation предотвращают прозрачную подмену endpoint; обычный HTTP/QR secret не обеспечивает такую защиту.
- **Человек с фотографией QR:** получает ограниченный bootstrap secret, но pairing требует Desktop approval, Android confirmation, fingerprint/transcript match и истекает/используется однократно. Сессия отменяется после завершения/тайм-аута.
- **Потерянный/скомпрометированный телефон:** revoke удаляет trust record; ключ по возможности защищён Keystore. Отзыв не стирает ранее сохранённые Materials.
- **Локальный malware под тем же Windows user/admin:** может вмешиваться в Desktop process или читать его доступные данные; MVP не обещает защиту от уже скомпрометированной ОС.
- **Пользователь сам отправляет секрет:** Nearby не пытается обнаруживать или блокировать пароли; sender и Desktop preview должны требовать явный выбор/подтверждение. Нет background clipboard read.

### Не покрываем

Компрометацию конечного устройства/ОС, физическое наблюдение QR, вредоносное содержимое, уже принятое пользователем, DoS на уровне Wi-Fi/AP, relay через скомпрометированный router. Rate limits и TLS уменьшают последствия, но не обеспечивают доступность сети.

### Vault/write safety

Network payload нельзя преобразовать в path, оригинал или file capture. Только typed text/url проходят в `App::capture`; пользовательское подтверждение предшествует вызову. Не добавлять endpoint для Markdown/SQLite или для записи файлов в Vault. SQLite/FTS обновляется действующим storage механизмом. Revoke и отклонение не удаляют/не меняют существующие данные.

## 6. План Windows + Android MVP

1. **Protocol contract (небольшой PR):** DTO, версии, строгая сериализация, limits, idempotency, security test vectors. Без сетевого listener и Vault writes.
2. **Desktop lifecycle/pairing (PR):** только Tauri service, выключен по умолчанию; DPAPI identity, TLS certificate pin payload, QR, explicit confirmation/revoke, firewall UX. Не менять schema Vault.
3. **Android sender (PR):** Kotlin native app/share target, QR scan, pinning, Keystore device identity, Local Network permission explanation, text/url send. Без clipboard polling.
4. **Desktop inbox review + capture adapter (PR):** bounded in-memory queue, preview/reject/accept, idempotent result; accept через `App::capture`; tests доказывают отсутствие записи до accept и появление обычного Inbox Material после accept/restart.
5. **Hardening/interoperability (PR):** Windows Private/Public profile, Android 16 opt-in/Android 17 mandatory permission paths, mDNS optional discovery, router isolation/IPv6/VPN; revoke/re-pair, resource/rate limits и egress tests.
6. **Release gate:** установить Windows artifact и Android build на реальные устройства; security review протокола; проверить backup/reopen/doctor/FTS и сообщения ошибок. Не сливать до CI и security review.
7. **Позже отдельными PR:** iOS native, файлы/изображения/PDF, системные share-target integrations, затем отдельное решение о foreground clipboard handoff. Background clipboard sync не планируется как MVP.

Ориентир — 6 обязательных реализационных этапов + RFC/review; Android/iOS/файлы разнесены, чтобы не блокировать текстовый MVP.

## 7. Ограничения платформ

### Windows

Windows Firewall блокирует inbound по умолчанию. Receiver должен иметь narrow inbound allow rule только для приложения/порта, Private profile и local subnet; Public/Domain profile не открывать автоматически. Не создавать firewall exception до явного включения Nearby. У корпоративного администратора может быть отключено слияние локальных rules; в этом случае UX показывает, что receiver недоступен, а не ослабляет firewall. Проверить смену Wi-Fi профиля и закрытие listener.

### Android

Native app получает управляемый share action и может использовать Keystore/certificate pinning. Локальный TCP, mDNS и `.local` resolution должны учитывать новый local-network runtime permission: Android 16 позволяет opt-in проверку, Android 17 требует permission для приложений, target SDK 37+. Нужны корректный rationale, отказ/отзыв permission path и тест на реальных target SDK. MVP не читает clipboard при background/foreground transitions. Android clipboard может содержать пароли/2FA; не копировать автоматически и не просить ненужных clipboard permissions.

### iOS

iOS требует native реализацию и объяснение Local Network access для Bonjour/локальных соединений. Mobile Safari/browser вариант не является защищённой заменой: пользовательский local endpoint не имеет обычного публично доверенного сертификата и браузер не предоставляет приложению произвольный trust store для QR pinning. Clipboard API браузера доступен в secure context и ограничен user activation/permission; Safari может показывать paste interaction. Universal Clipboard требует близости, одного Apple Account, Wi-Fi, Bluetooth и Handoff. Поэтому iOS в отдельном этапе как native explicit Share Extension/Share Sheet target; фонового clipboard sync не обещаем.

## 8. Критерии тестирования

### Protocol/security

- Правильный pin проходит; неверный pin, hostname/certificate mismatch, неизвестный/revoked client cert и неизвестное устройство отвергаются до обработки payload.
- Pairing только при активном временном окне, одноразовом token, правильном transcript и двух пользовательских согласиях; timeout, replay, QR reuse и лимит попыток проверены.
- Подписанный запрос принимается ровно один раз; replay nonce/transfer ID не создаёт duplicate Material; revoke срабатывает без перезапуска.
- Malformed JSON, unknown fields/type, oversized body, path fields, long URL, invalid UTF-8, slow body, flood и concurrent connection limit безопасно отвергаются.
- Packet capture подтверждает отсутствие payload/token в открытом виде. Network egress вне LAN отсутствует; mDNS не содержит content/device secrets.

### Product/storage

- До Accept нет source Markdown, SQLite row, FTS entry или original file; Reject/timeout оставляет Vault неизменным.
- Accept text/url вызывает существующий app capture path; материал после restart доступен во «Входящие», поиск/FTS работает, Metadata и source validation соблюдены.
- Повтор после потерянного ответа возвращает тот же Material result и не дублирует запись.
- Невалидный URL не становится file path; протокол не может вызывать `Capture::File`.
- Offline use, stale pairing, disable while queued, Windows sleep/wake, network change, Wi-Fi client isolation, IPv4/IPv6 и Windows firewall denial проверены.

### Platforms

- Windows native: install, enable/disable, Private/Public/Domain firewall behavior, no unexpected listener after quit/suspend.
- Android: current stable + target SDK 37 permission accept/deny/revoke, Share Sheet, QR pin, process background/return, resend/idempotency.
- iOS — вне MVP; отдельный compatibility spike до начала этапа.

## 9. Исследовательские выводы и уверенность

- **GREEN:** текущий Desktop имеет Rust application API `App::capture(Capture::Text | Url)`; Tauri runtime держит App/Vault отдельно от WebView. Существующий Capture поддерживает text/url и неизменённый canonical storage flow. Evidence: `rust/crates/vemi-core/src/ports.rs`, `rust/crates/vemi-app/src/lib.rs`, `rust/crates/vemi-contract/src/lib.rs`, `apps/desktop/src-tauri/src/main.rs`.
- **GREEN:** native TLS pinning + одноразовый bootstrap secret + device proof реализуемы без cloud. Loopback prototype проходит успешный pin/pair/send, неверный сертификат/token, replay, отказ и revoke. Prototype не является production implementation или mobile integration test.
- **GREEN:** Android 17 target SDK 37+ local-network protection требует runtime permission; Windows firewall defaults inbound block; browser clipboard APIs имеют secure-context/user-activation constraints (см. ссылки).
- **YELLOW:** Windows firewall UX, DPAPI integration, Android Keystore client auth и реальная межсеточная работа ещё не собраны в продукте и нуждаются в native device tests.
- **YELLOW:** mDNS удобен, но не является необходимым для QR MVP и может потребовать broad Android permission; первая версия может начать с QR/manual endpoint, затем добавить system-mediated discovery.
- **RED / NOT VERIFIED:** независимый Architecture Court critique/alternative не выполнялся, потому что пользовательский scope запрещает субагентов. Это RFC для review, не окончательное security approval. Перед production implementation нужен независимый protocol/security review и реальные Windows + Android checks.

## Источники

- [Vemi Desktop architecture](architecture.md), [storage contract](storage.md), [Material model](material-model.md).
- [KDE Connect protocol reference](https://github.com/KDE/kdeconnect-meta/blob/work/protocol-schemas/protocol.md) — identity, pair packets и TLS certificate fields.
- [LocalSend protocol](https://github.com/localsend/protocol) — native REST/TLS и явное замечание, что browser download использует HTTP, потому что браузеры отвергают self-signed certificates.
- [Apple Universal Clipboard requirements](https://support.apple.com/en-us/102430).
- [Apple local network privacy](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy) и [UIPasteboard](https://developer.apple.com/documentation/uikit/uipasteboard).
- [Android local network permission](https://developer.android.com/privacy-and-security/local-network-permission), [Android secure clipboard handling](https://developer.android.com/privacy-and-security/risks/secure-clipboard-handling).
- [MDN Clipboard API security considerations](https://developer.mozilla.org/en-US/docs/Web/API/Clipboard_API).
- [Windows Firewall rules](https://learn.microsoft.com/en-us/windows/security/operating-system-security/network-security/windows-firewall/rules).
