<div align="center">

# Pixel Pal

**Пиксель-арт компаньон для рабочего стола Windows, который реагирует на то, что вы делаете за ПК**

[![Release](https://img.shields.io/github/v/release/vaban-ru/pixel-pal?style=flat-square&color=50a8eb)](https://github.com/vaban-ru/pixel-pal/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/vaban-ru/pixel-pal/total?style=flat-square&color=5fc97c)](https://github.com/vaban-ru/pixel-pal/releases)
[![Platform](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D6?style=flat-square&logo=windows&logoColor=white)](https://github.com/vaban-ru/pixel-pal/releases/latest)
[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?style=flat-square&logo=tauri&logoColor=white)](https://tauri.app/)
[![Rust](https://img.shields.io/badge/Rust-stable-DEA584?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![TypeScript](https://img.shields.io/badge/TypeScript-5.7-3178C6?style=flat-square&logo=typescript&logoColor=white)](https://www.typescriptlang.org/)
[![License](https://img.shields.io/badge/License-MIT-a78bfa?style=flat-square)](#лицензия)

<br />

![Pixel Pal Demo](assets/demo.gif)

</div>

Живёт поверх окон, следит взглядом за курсором, реагирует на ваши действия (вайбкодинг, печать, музыку, видео, уборку корзины), показывает системные уведомления Windows, напоминает делать перерывы и поддерживает кастомные JSON-скины (включая генерацию через нейросети).

---

## Возможности

- **Реакции на активность за ПК** (нативный мониторинг через Win32 + Windows Media SMTC, без кейлоггинга):
  - **Печать** — достаёт механическую клавиатуру и стучит лапками в такт.
  - **Музыка** (Spotify, Яндекс Музыка, YouTube Music, AIMP и любые медиасессии Windows) — надевает наушники, качает головой в ритм и пускает ноты `♪ ♫`.
  - **Удаление файлов в Корзину** — берёт метлу и убирается с облачками пыли.
  - **Просмотр видео** (YouTube, Twitch, Кинопоиск, Netflix, VLC, MPV и др.) — надевает 3D-очки и ест попкорн.
  - **Вайбкодинг** (Antigravity, Cursor, Windsurf, Claude Code, Codex, OpenCode, Aider и др.) — надевает тёмные неоновые очки, ставит кофе и расслабленно качается с искрами `✨ ⚡`.
  - **Кодинг** (VS Code, JetBrains, терминалы) — надевает очки разработчика и ставит кружку кофе (и печатает, когда пишете код).
  - **Игры** — надевает наушники и берёт геймпад.
  - **Чаты / чтение** — показывает мини-облачко чата или открытую книгу.
- **Живой характер и эмоции**:
  - 13+ случайных эмоций в простое (радость, восторг, подмигивание, задумчивость, скука, подозрительность, глитч, зевок и др.).
  - Саркастичные и недовольные реплики при клике.
  - Сон при длительном бездействии и плавное слежение зрачками за курсором.
- **Умные напоминания о перерывах** — считают реальное время активности, сами сбрасываются, когда вы отходите от ПК, и переходят в настойчивый режим, если игнорировать перерыв.
- **Системные уведомления Windows** — читает локальную БД уведомлений Windows (`wpndatabase.db`) с анти-спам группировкой и списком исключений.
- **Кастомные скины (`companion-skin/1` / `chip-skin/1`)**:
  - Встроенные скины: **Clawd** и **Robo-cube**.
  - В панели управления есть готовый промпт для генерации новых персонажей в ChatGPT / Claude / Gemini, валидатор JSON и живое превью.
- **Удобное управление**:
  - Перетаскивание мышкой в любую точку экрана (позиция сохраняется).
  - Масштабирование через `Ctrl + колесо мыши`.
  - Панель управления со светлой/тёмной/системной темой, режимом «Не беспокоить», автозапуском с Windows и автоскрытием в полноэкранных играх и видео.

---

## Установка

Скачайте готовый `pixel-pal.exe` со страницы [Releases](https://github.com/vaban-ru/pixel-pal/releases) и запустите — на Windows 10/11 ничего дополнительно устанавливать не нужно (используется системный **WebView2**).

---

## Разработка и сборка из исходников

Для разработки и сборки понадобятся:

- **Windows 10 / 11** (64-bit)
- **Node.js** 18+ (рекомендуется 20/22 LTS) и `npm`
- **Rust** (stable toolchain, `rustup` + `cargo`)
- **Visual Studio C++ Build Tools** (компонент *Desktop development with C++* / MSVC)
- **Microsoft Edge WebView2 Runtime** (установлен по умолчанию в Windows 10/11)

1. Клонируйте репозиторий и перейдите в папку проекта:

```bash
git clone https://github.com/vaban-ru/pixel-pal.git
cd pixel-pal
```

2. Установите зависимости фронтенда:

```bash
npm install
```

3. Запустите приложение в режиме разработки (Vite dev-server + горячая перезагрузка + Rust-бэкенд):

```bash
npm run tauri dev
```

---

## Сборка релиза

### Собрать исполняемый файл без установщика (быстро)

```bash
npm run tauri build -- --no-bundle
```

Готовый файл появится по пути:
`src-tauri/target/release/pixel-pal.exe`

### Собрать установщики Windows (NSIS `.exe` и `.msi`)

```bash
npm run tauri build
```

Установщики будут собраны в `src-tauri/target/release/bundle/`.

---

## Структура проекта

```text
├── index.html                  # Основное прозрачное окно компаньона
├── settings.html               # Окно панели управления (настройки и редактор скинов)
├── src/
│   ├── companion.ts            # Цикл анимации, эмоции, реакции на активности и клики
│   ├── companion.css           # Стили окна компаньона и облачка сообщений
│   ├── skinEngine.ts           # Пиксельный рендерер спрайтов и валидатор JSON-скинов
│   ├── activitySprites.ts      # Пиксельные спрайты для активностей (клавиатура, метла, попкорн и др.)
│   ├── settings.ts / .css      # Логика и дизайн-система панели управления
│   ├── sound.ts                # Синтезированные Web Audio сигналы
│   ├── types.ts                # Общие TypeScript-типы
│   └── skins/
│       ├── index.ts            # Реестр встроенных и пользовательских скинов
│       ├── clawd.json          # Встроенный скин Clawd
│       └── robo-cube.json      # Встроенный скин Robo-cube
└── src-tauri/
    ├── Cargo.toml              # Зависимости Rust (Tauri v2, windows 0.58, rusqlite)
    ├── tauri.conf.json         # Конфигурация окон и сборки Tauri
    ├── capabilities/           # Права доступа Tauri v2
    └── src/
        ├── lib.rs              # Команды Tauri, системный трей, фоновый цикл мониторинга
        ├── activity.rs         # Детектор активностей (клавиатура, SMTC музыка/видео, корзина, окна)
        ├── notifications.rs    # Наблюдатель системных уведомлений Windows
        ├── win_monitor.rs      # Курсор, простой (idle), полноэкранный режим, автозагрузка
        └── storage.rs          # Сохранение настроек и пользовательских скинов в %APPDATA%
```

---

## Где хранятся настройки и кастомные скины

Все пользовательские данные сохраняются локально в:

```text
%APPDATA%\com.vaban.pixel-pal\
├── settings.json   # Настройки приложения и позиция окна
└── skins\          # Загруженные пользовательские .json скины
```

---

## Приватность

- Приложение работает **полностью локально** и не отправляет никаких данных в сеть.
- Отслеживание печати использует только факт нажатия клавиши (`GetAsyncKeyState` по списку кодов) для запуска анимации — символы и текст никуда не записываются и не сохраняются.

---

## Лицензия

MIT
