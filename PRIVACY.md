# Privacy policy

**English** | [Русский](#политика-приватности)

Pixel Pal has no accounts, analytics, telemetry or ads. The developer receives no data from the app.

## Internet connections

The Windows and macOS apps connect only to GitHub, and only for updates:

- **Update check.** Shortly after launch, the app asks the GitHub API for the latest release. You can turn this off with "Auto-check for updates on startup" in the settings. You can also run the check by hand.
- **Update download.** The new version is downloaded from GitHub Releases only when you choose to install it.

Like any web server, GitHub sees your IP address and the request's user agent (`pixel-pal-updater` for the update check). The app adds no information about you. GitHub handles these requests under the [GitHub Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

## Local network

The External Display feature is on by default and can be turned off in the settings. While it is on, the app announces itself on your local network so that the Android app can find it. The announcement includes your computer's name, the connection port, the current character's name and whether a device is connected.

An optional iOS Safari web app (PWA) server is off by default and can be enabled in the settings. When enabled, the app serves its self-contained web interface directly over your local network using HTTP and WebSocket on the same external display port with zero internet or external CDN requests. The pairing QR code encodes `http://<lan-ip>:47831/?pin=<6-digit-pin>` over unencrypted local Wi-Fi HTTP, protected by `Host`/`Origin` allowlist validation, failed-PIN lockout, and automatic PIN rotation. When both External Display and the iOS web app are turned off, no local network sockets or listener threads are kept open.

After you pair a device with a QR code or PIN, the app sends it the character's picture, speech bubbles (which can include notification and reminder text and elapsed break time), Pixel Hub data (including recent notifications and clipboard history) and sound effects with their volume levels. This traffic goes directly between your devices and is not encrypted, so use it on a network you trust.

## Data on your computer

On macOS, data is stored in `~/Library/Application Support/com.vaban.pixel-pal`. Enabling launch at login creates `~/Library/LaunchAgents/com.vaban.pixel-pal.plist`. The app uses local system APIs for activity, clipboard and system metrics. When Music, Spotify or VLC is running, macOS may request Automation access for track details and playback controls.

On macOS, notification reactions and audio analysis are off by default. When enabled, Accessibility reads visible notification banners and ScreenCaptureKit supplies system audio for the beat detector. Audio samples are processed locally in memory and discarded. Screenshot capture uses the screen recording permission.

Motion preferences and character animation profiles are stored locally. Reactions use existing activity signals and do not save cursor paths or keystrokes.

On Windows, settings (including separate volumes for impacts, notifications and clicks), custom characters, achievements, activity statistics, reminders and the optional memory are stored in `%APPDATA%\com.vaban.pixel-pal`. Memory is off until you enable it. Uninstalling the app does not delete this folder; you can delete it yourself.

- **Typing:** the app notices that a key was pressed, not which one, and never records text. When the Windows `WH_KEYBOARD_LL` fallback is active for `PrtSc` (while Windows still holds the system `PrintScreen` hotkey), Windows passes keyboard events through the local callback, which checks `vkCode != 0x2C` in O(1) and immediately forwards all non-`PrtSc` keys via `CallNextHookEx` without inspecting or recording them.
- **Notifications, media and active windows:** read on your computer so the character can react to them. If you choose a custom notification audio file, only its local file path is stored and the audio is decoded locally in memory. When notification-sound suppression is enabled on Windows, the app keeps a local backup of the original Windows notification sound settings in `suppressed_notif_sounds.json` strictly so it can restore your system chimes when disabled or closed.
- **Clipboard:** used for the clipboard history and helper. Clipboard history stores copied text (after secret/JWT filtering) and PNG images locally: at most the 2 most recent text items and 1 recent PNG image (up to 512 KB) stay in RAM, while older entries and images larger than 512 KB are spooled **unencrypted** to `%TEMP%\com.vaban.pixel-pal\clip_spool` on Windows (or the system temporary directory on macOS). Spooled files persist across app exits until Pixel Pal's post-reboot `boot.meta` check runs on the next launch (since the OS may not wipe `%TEMP%` on reboot), or until cleared in Pixel Hub or evicted by the 40-item or 128 MB storage cap. Detected API keys and private keys are never added to history. The nine manual text slots are kept in memory until the app closes; only shortcut assignments are saved, and slot contents are not included in the External Display protocol. Text and images copied to the system clipboard can appear in clipboard history.
- **Screenshots:** go to your clipboard or to a file you choose. When the Windows `WH_KEYBOARD_LL` fallback is active for `PrtSc`, Windows passes keyboard events through the local callback, which checks `vkCode != 0x2C` in O(1) and immediately forwards all non-`PrtSc` keys via `CallNextHookEx` without inspecting or recording them.
- **Smoke Timer:** if enabled, your local schedule, quota settings and daily counters are stored locally in `smoke_timer.json`.
- **Achievements & wardrobe:** progress counters (active days, time in apps/music/AI editors, breaks, cleanups, background tasks, best typing speed, throws, screenshots, first/last active dates, unlocked tiers, secrets and equipped wardrobe items) stay strictly local in `achievements.json`. Visual effects such as the moon phase are calculated locally with no internet requests.
- **Crash log:** if the app ever crashes unexpectedly, technical error details (app version, OS, panic message, source location and backtrace) are written locally to `crash.log` in the data folder. It is never uploaded anywhere unless you choose to share it when reporting a bug.

## Questions

Open an issue at <https://github.com/vaban-ru/pixel-pal/issues>.

---

# Политика приватности

В Pixel Pal нет аккаунтов, аналитики, телеметрии и рекламы. Разработчик не получает от приложения никаких данных.

## Подключения к интернету

Приложения для Windows и macOS обращаются только к GitHub и только за обновлениями:

- **Проверка обновлений.** Вскоре после запуска приложение запрашивает у GitHub API последний релиз. Это можно отключить в настройках: «Автопроверка обновлений при запуске». Проверку можно запустить и вручную.
- **Загрузка обновления.** Новая версия скачивается с GitHub Releases, только когда вы сами решите её установить.

Как и любой веб-сервер, GitHub видит ваш IP-адрес и user agent запроса (при проверке обновлений это `pixel-pal-updater`). Сведений о вас приложение не добавляет. GitHub обрабатывает такие запросы по [своим правилам приватности](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

## Локальная сеть

Внешний экран включён по умолчанию, его можно отключить в настройках. Пока он включён, приложение объявляет о себе в локальной сети, чтобы его нашло приложение для Android. В объявлении есть имя компьютера, порт подключения, имя текущего персонажа и признак того, что устройство уже подключено.

Отдельный сервер веб-приложения для iOS Safari (PWA) по умолчанию выключен и включается в настройках. Когда он включён, приложение отдаёт полностью автономный веб-интерфейс напрямую по вашей локальной сети через HTTP и WebSocket на том же порту внешнего экрана без каких-либо запросов в интернет или к внешним CDN. QR-код подключения содержит URL `http://<lan-ip>:47831/?pin=<6-значный-pin>` по незашифрованному локальному Wi-Fi HTTP, защищённому проверкой списка разрешённых `Host`/`Origin`, блокировкой при переборе PIN и автоматической ротацией PIN. Когда и Внешний экран, и веб-приложение для iOS выключены, сетевые сокеты и фоновые потоки сервера не удерживаются открытыми.

После подключения устройства по QR-коду или PIN на него передаются изображение персонажа, облачка (в них могут быть текст уведомлений и напоминаний и длительность текущего отдыха), данные Pixel Hub (включая последние уведомления и историю буфера обмена) и звуковые эффекты с указанием громкости. Данные идут напрямую между вашими устройствами и не шифруются, поэтому пользуйтесь этой функцией в сети, которой доверяете.

## Данные на вашем компьютере

В macOS данные хранятся в `~/Library/Application Support/com.vaban.pixel-pal`. При включении автозапуска создаётся файл `~/Library/LaunchAgents/com.vaban.pixel-pal.plist`. Приложение получает данные об активности, буфере обмена и нагрузке локально через системные функции. Когда запущена «Музыка», Spotify или VLC, macOS может запросить разрешение на автоматизацию для получения сведений о треке и управления воспроизведением.

В macOS реакции на уведомления и анализ звука по умолчанию выключены. При включении этих функций «Универсальный доступ» позволяет читать видимые баннеры уведомлений, а ScreenCaptureKit передаёт системный звук для определения ритма. Звук обрабатывается локально в памяти и не сохраняется. Для скриншотов используется разрешение на запись экрана.

Настройки движения и профили анимаций персонажей хранятся локально. Реакции используют уже доступные сигналы активности. Траектории курсора и нажатые клавиши не сохраняются.

В Windows настройки (включая громкость ударов, уведомлений и кликов), свои персонажи, достижения, статистика активности, напоминания и память хранятся в `%APPDATA%\com.vaban.pixel-pal`. Память выключена, пока вы её не включите. При удалении приложения эта папка остаётся, её можно удалить вручную.

- **Печать:** приложение замечает сам факт нажатия, но не знает, какая клавиша нажата, и не записывает текст. Когда в Windows активен резервный хук `WH_KEYBOARD_LL` для `PrtSc` (пока Windows удерживает системное сочетание `PrintScreen`), Windows передаёт события клавиатуры в локальный обработчик, который за O(1) проверяет `vkCode != 0x2C` и немедленно передаёт все остальные клавиши дальше через `CallNextHookEx`, не анализируя и не записывая их.
- **Уведомления, медиа и активные окна:** читаются на вашем компьютере, чтобы персонаж на них реагировал. При выборе собственного файла звука уведомления сохраняется только локальный путь к нему, а декодирование выполняется локально в памяти. При включённом подавлении системного звука уведомлений в Windows приложение сохраняет локальную резервную копию исходных звуковых настроек уведомлений Windows в `suppressed_notif_sounds.json` исключительно для восстановления системных звуков при отключении опции или закрытии приложения.
- **Буфер обмена:** используется для истории и подсказок. История буфера хранит скопированный текст (после фильтрации секретов и JWT) и PNG-изображения локально: в оперативной памяти (RAM) остаются не более 2 последних текстовых элементов и 1 последнее PNG-изображение размером до 512 КБ, а более старые записи и изображения больше 512 КБ сбрасываются **без шифрования** во временную папку `%TEMP%\com.vaban.pixel-pal\clip_spool` в Windows (или в системную временную директорию в macOS). Файлы сохраняются после закрытия приложения до следующего запуска Pixel Pal после перезагрузки ОС, когда срабатывает проверка `boot.meta` (так как ОС может не очищать `%TEMP%` при перезагрузке), либо до ручной очистки в Pixel Hub или вытеснения по лимиту 40 записей / 128 МБ. Обнаруженные API-ключи и приватные ключи в историю не попадают. Девять текстовых слотов хранятся в оперативной памяти до закрытия приложения; сохраняются только назначения горячих клавиш, а содержимое слотов не передаётся на внешний экран. Текст и изображения, скопированные в системный буфер, могут попасть в историю буфера.
- **Скриншоты:** попадают в буфер обмена или в выбранный вами файл. Когда в Windows активен резервный хук `WH_KEYBOARD_LL` для `PrtSc`, обработчик за O(1) проверяет `vkCode != 0x2C` и немедленно передаёт все остальные клавиши дальше через `CallNextHookEx`, не анализируя и не записывая их.
- **Таймер перекуров (Smoke Timer):** при включении расписание, лимиты и дневные счётчики хранятся только локально в `smoke_timer.json`.
- **Достижения и гардероб:** счётчики прогресса (дни вместе, время в программах/музыке/ИИ-редакторах, перерывы, уборки, фоновые задачи, лучшая скорость печати, броски, скриншоты, даты первой и последней активности, открытые уровни, секретные ачивки и надетые вещи) хранятся только локально в `achievements.json`. Визуальные эффекты, включая фазу луны, вычисляются локально без обращения в интернет.
- **Журнал сбоев:** при неожиданном падении технические сведения об ошибке (версия, ОС, текст ошибки, место в коде и стек вызовов) записываются локально в `crash.log` в папке данных. Файл никуда не отправляется — вы можете приложить его к баг-репорту по своему желанию.

## Вопросы

Создайте issue: <https://github.com/vaban-ru/pixel-pal/issues>.
