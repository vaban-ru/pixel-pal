<div align="center">

# Pixel Pal

**Пиксель-арт компаньон для рабочего стола Windows, который реагирует на то, что вы делаете за ПК**

[English](README.md) | **Русский**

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
  - **Вайбкодинг** (Antigravity, Cursor, Windsurf, Claude Code, Codex, OpenCode, Aider, Cline, Kiro, Trae и др.) — надевает тёмные неоновые очки, ставит кофе и расслабленно качается с искрами `✨ ⚡`.
  - **Печать** — достаёт механическую клавиатуру и стучит лапками в такт.
  - **Музыка** (Spotify, Яндекс Музыка, YouTube Music, AIMP и любые медиасессии Windows) — надевает наушники, качает головой в ритм и пускает ноты `♪ ♫`.
  - **Удаление файлов в Корзину** — берёт метлу и убирается с облачками пыли.
  - **Просмотр видео** (YouTube, Twitch, Кинопоиск, Netflix, VLC, MPV и др.) — надевает 3D-очки и ест попкорн.
  - **Кодинг** (VS Code, JetBrains, терминалы) — надевает очки разработчика и ставит кружку кофе (и печатает, когда пишете код).
  - **Игры / чаты / чтение** — надевает наушники с геймпадом, показывает мини-облачко чата или открытую книгу.
- **Живой характер и эмоции**:
  - 13+ случайных эмоций в простое (`happy`, `excited`, `wink`, `smug`, `thinking`, `bored`, `sad`, `suspicious`, `surprised`, `glitch`, `dizzy`, `yawn`, `focus`).
  - Саркастичные и недовольные реплики при клике.
  - Сон при длительном бездействии и плавное слежение зрачками за курсором.
- **Умные напоминания о перерывах** — считают реальное время активности, сами сбрасываются, когда вы отходите от ПК, и переходят в настойчивый режим при игнорировании.
- **Системные уведомления Windows** — читает локальную БД уведомлений Windows (`wpndatabase.db`) с анти-спам группировкой, списком исключений и опцией **замены стандартных всплывающих баннеров Windows** (уведомления показывает только Pixel Pal).
- **Встроенные и свои скины (`companion-skin/1` / `chip-skin/1`)** — 5 встроенных персонажей, промпт для генерации новых через нейросети, живой валидатор/превью и экспорт любого скина в `.json` для обмена.
- **Удобное управление**:
  - Перетаскивание мышкой (позиция сохраняется), масштабирование через `Ctrl + колесо мыши`.
  - Панель управления с локализацией **RU / EN**, светлой/тёмной/системной темой, режимом «Не беспокоить» (усыпляет помощника), автозапуском с Windows, автоскрытием в полноэкранных играх/видео и **автообновлением в 1 клик** с GitHub Releases.

---

## Скины и создание своих персонажей

В Pixel Pal уже встроены 5 пиксель-арт скинов: **Clawd**, **Robo-cube**, **Cyber Octopus**, **Friendly Ghost** и **Clippy**.

<div align="center">

![Встроенные скины Pixel Pal](assets/skins.png)

</div>

Хотите добавить своего персонажа, питомца, героя игры или маскота?
1. Откройте **Панель управления** (ПКМ по помощнику или кнопка шестерёнки) → **Скины и промпт**.
2. Нажмите **Скопировать промпт** и отправьте его в ChatGPT, Claude или Gemini вместе с описанием персонажа (или картинкой).
3. Вставьте полученный JSON (или загрузите `.json`-файл) в редактор — Pixel Pal сразу проверит его и покажет анимированное превью.
4. Нажмите **Сохранить и применить**, а чтобы поделиться любым скином с друзьями — нажмите кнопку **↓** на карточке скина для выгрузки в `.json`!

---

## Установка

Скачайте готовый `pixel-pal.exe` со страницы [Releases](https://github.com/vaban-ru/pixel-pal/releases/latest) и запустите — на Windows 10/11 ничего дополнительно устанавливать не нужно (используется системный **WebView2**).

---

## Разработка и сборка из исходников

### Требования

- **Windows 10 / 11** (64-bit)
- **Node.js** 18+ (рекомендуется 20/22 LTS) и `npm`
- **Rust** (stable toolchain, `rustup` + `cargo`)
- **Visual Studio C++ Build Tools** (компонент *Desktop development with C++* / MSVC)
- **Microsoft Edge WebView2 Runtime** (установлен по умолчанию в Windows 10/11)

### Запуск в режиме разработки

```bash
git clone https://github.com/vaban-ru/pixel-pal.git
cd pixel-pal
npm install
npm run tauri dev
```

### Сборка релиза

Быстрая сборка отдельного `.exe` без установщика:

```bash
npm run tauri build -- --no-bundle
```

Готовый файл: `src-tauri/target/release/pixel-pal.exe`

Сборка установщиков Windows (NSIS `.exe` и `.msi`):

```bash
npm run tauri build
```

Установщики появятся в `src-tauri/target/release/bundle/`.

---

## Структура проекта

```text
├── index.html                  # Основное прозрачное окно компаньона
├── settings.html               # Окно панели управления (настройки и редактор скинов)
├── assets/
│   └── demo.gif                # Гифка с демонстрацией режимов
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
