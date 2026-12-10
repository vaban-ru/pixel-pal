<div align="center">

# Pixel Pal

**A pixel-art desktop companion for Windows that reacts in real time to what you're doing at your PC**

**English** | [Русский](README.ru.md)

[![Release](https://img.shields.io/github/v/release/vaban-ru/pixel-pal?style=flat-square&color=50a8eb)](https://github.com/vaban-ru/pixel-pal/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/vaban-ru/pixel-pal/total?style=flat-square&color=5fc97c)](https://github.com/vaban-ru/pixel-pal/releases)
[![Platform](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D6?style=flat-square&logo=windows&logoColor=white)](https://github.com/vaban-ru/pixel-pal/releases/latest)
[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?style=flat-square&logo=tauri&logoColor=white)](https://tauri.app/)
[![Rust](https://img.shields.io/badge/Rust-stable-DEA584?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![TypeScript](https://img.shields.io/badge/TypeScript-5.7-3178C6?style=flat-square&logo=typescript&logoColor=white)](https://www.typescriptlang.org/)
[![License](https://img.shields.io/badge/License-MIT-a78bfa?style=flat-square)](#license)

<br />

![Pixel Pal Demo](assets/demo.gif)

</div>

Pixel Pal sits cleanly on top of your Windows desktop, tracks your cursor with its eyes, plays crisp pixel-art mini-scenes when idle, reacts to your live PC activity and cross-app habits (vibecoding, typing, music beats, video, recycle bin cleanup, coding, gaming, chatting, reading), surfaces Windows notifications, reminds you to take breaks, unlocks pixel accessories, and supports custom JSON skins — including AI-generated ones.

---

## Features

- **Real-time PC activity reactions** (native Win32 + Windows Media SMTC + WASAPI audio loopback, zero keylogging):
  - **Vibecoding** (Antigravity, Cursor, Windsurf, Claude Code, Codex, OpenCode, Aider, Cline, Kiro, Trae, etc.) — puts on dark neon shades, brews coffee, grooves with `✨ ⚡` sparks, and drops dry remarks about your prompts.
  - **Typing** — pulls out a mechanical keyboard after 2+ seconds of sustained typing and taps keys with alternating paws.
  - **Music & Real-Time Audio Beat** (Spotify, Yandex Music, YouTube Music, AIMP, and any active Windows SMTC / system audio) — puts on headphones, bounces to the real WASAPI bass beat, draws a 5-bar pixel equalizer, floats `♪ ♫` notes, and reveals a **hover Mini-Player** (`⏮ ⏯ ⏭` + track title).
  - **Deleting to Recycle Bin** — grabs a wooden broom and sweeps up after you with dust puffs.
  - **Watching video** (YouTube, Twitch, Netflix, VLC, MPV, etc.) — puts on retro 3D glasses, smiles with open eyes, and munches popcorn.
  - **Coding** (VS Code, JetBrains IDEs, terminals) — wears dev glasses and keeps a steaming coffee mug on the desk (plus types when you do).
  - **Gaming / Chatting / Reading** — switches to a gamepad + headphones, floating chat icon, or open book.
- **8 Crisp Pixel-Art Idle Mini-Scenes** (pixel-perfect, zero blur/stretching, works automatically on custom skins too):
  - **Coffee break**, **Butterfly chase**, **3-ball juggling**, **Stroll with dust puffs**, **Waving hello**, **Reading a book**, **Retro handheld gaming**, and **Cozy pillow nap**.
- **Smart Action-Chain Reactions & Rich Personality (RU + EN)**:
  - Reacts to **connected PC habits**: escaping from coding to YouTube/games/chat/docs/Recycle Bin, returning from videos/games back to code, coding or gaming with music, instant chat jump after a notification, rapid Alt-Tab bursts, long marathons, turbo typing, night-owl sessions, creative apps (Figma, Photoshop, Blender, Premiere, etc.), and time-of-day greetings.
  - **Shake-to-Dizzy**: grab and vigorously shake Pixel Pal with your mouse to make it dizzy with orbiting pixel stars and grumpy quips.
  - **Sarcastic poke reactions** (with escalation when spammed), 3-stage natural blinking, dynamic pupil sizes (`S`/`M`/`L`), and cozy pillow sleep when idle.
- **Smart Extras & Achievements**:
  - **Drop Zone**: drag & drop any file onto Pixel Pal to move it to the Windows Recycle Bin (with confirmation), or drop a `.json` skin file for instant live try-on.
  - **Download & Heavy Process Watcher**: keeps watch with a magnifying glass during long browser downloads or heavy renders/builds (`ffmpeg`, `blender`, `cargo`, etc.) and notifies you when done.
  - **Smart Clipboard Hints**: shows a color swatch when copying `#HEX` codes and readable local dates for Unix timestamps.
  - **Unlockable Pixel Accessories**: earn achievements through daily PC habits and equip a Crown, Night Cap, Halo, Top Hat, Gold Headphones, or Deal-With-It Glasses on top of any skin.
- **Smart break reminders** — tracks real active PC time, auto-resets when you step away (configurable idle threshold up to 30 min), and delivers varied sarcastic reminders in soft and escalated modes.
- **Windows notifications** — reads the local Windows notification database (`wpndatabase.db`) with anti-spam grouping, an app ignore list, and an optional setting to **replace native Windows toast popups** so only Pixel Pal displays them.
- **Multi-frame built-in & custom skins (`companion-skin/1` / `chip-skin/1`)** — 5 animated built-in characters (`base`, `idle2`, `bounce`, `happy`, `sleep`, `angry`), AI skin generator prompt, live JSON validator/preview, tight opaque-bounds prop alignment, and 1-click `.json` export.
- **Native desktop UX**:
  - Drag anywhere on screen (position is remembered), resize smoothly with `Ctrl + Mouse Wheel`, and automatic **screen-edge shifting** so bubbles and side props never clip in screen corners.
  - Control Panel with **RU / EN** localization, Light / Dark / System themes, Do Not Disturb (puts Pixel Pal to sleep on a pillow), Windows autostart, auto-hide in fullscreen games & videos, and **one-click auto-updates** from GitHub Releases.

---

## Skins & Creating Your Own

Pixel Pal ships with 5 built-in pixel-art skins: **Clawd**, **Robo-cube**, **Cyber Octopus**, **Friendly Ghost**, and **Clippy**.

<div align="center">

![Pixel Pal Built-in Skins](assets/skins.png)

</div>

Want your own character, pet, game hero, or anime mascot?
1. Open the **Control Panel** (right-click the companion or use the system tray icon) → **Skins & Prompt**.
2. Click **Copy Prompt** and paste it into ChatGPT, Claude, or Gemini along with your character description (or reference image).
3. Paste the generated JSON (or load a `.json` file) into the studio — Pixel Pal validates it in real time and shows a live animated preview.
4. Click **Save & Apply** to install it, or click the **↓** button on any skin card to export and share it as `.json`!

---

## Installation

Download `pixel-pal.exe` from the [Releases](https://github.com/vaban-ru/pixel-pal/releases/latest) page and run it — no extra runtime installation is needed on Windows 10/11 (uses the built-in **WebView2**).

---

## Development & Building from Source

### Prerequisites

- **Windows 10 / 11** (64-bit)
- **Node.js** 18+ (20/22 LTS recommended) & `npm`
- **Rust** (stable toolchain via `rustup` + `cargo`)
- **Visual Studio C++ Build Tools** (*Desktop development with C++* / MSVC)
- **Microsoft Edge WebView2 Runtime** (preinstalled on Windows 10/11)

### Run in dev mode

```bash
git clone https://github.com/vaban-ru/pixel-pal.git
cd pixel-pal
npm install
npm run tauri dev
```

### Build a release binary

Fast standalone `.exe` (no installer bundle):

```bash
npm run tauri build -- --no-bundle
```

Output binary: `src-tauri/target/release/pixel-pal.exe`

Full Windows installers (NSIS `.exe` and `.msi`):

```bash
npm run tauri build
```

Output installers: `src-tauri/target/release/bundle/`

---

## Project Structure

```text
├── index.html                  # Transparent always-on-top companion window
├── settings.html               # Control Panel window (settings & skin studio)
├── assets/
│   ├── demo.gif                # Mascot showcase GIF
│   └── skins.png               # Built-in 5-skin gallery preview
├── src/
│   ├── companion.ts            # Animation loop, mini-scenes, action-chain reactions & drag/shake
│   ├── companion.css           # Companion stage, edge-aware speech bubble & mini-player styles
│   ├── skinEngine.ts           # Crisp pixel-art renderer, opaque bounds, VFX & JSON validator
│   ├── activitySprites.ts      # Pixel-art activity & mini-scene props + unlockable accessories
│   ├── achievements.ts         # Achievement definitions & accessory progression
│   ├── i18n.ts                 # RU / EN UI strings & rich dialogue / combo phrase pools
│   ├── settings.ts / .css      # Control Panel logic & themeable design system
│   ├── sound.ts                # Synthesized Web Audio sound effects
│   ├── types.ts                # Shared TypeScript types
│   └── skins/
│       ├── index.ts            # Built-in & custom skin registry
│       ├── clawd.json          # Built-in multi-frame Clawd skin
│       ├── robo-cube.json      # Built-in multi-frame Robo-cube skin
│       ├── cyber-octopus.json  # Built-in multi-frame Cyber Octopus skin
│       ├── friendly-ghost.json # Built-in multi-frame Friendly Ghost skin
│       └── clippy.json         # Built-in multi-frame Clippy skin
└── src-tauri/
    ├── Cargo.toml              # Rust dependencies (Tauri v2, windows 0.58, rusqlite)
    ├── tauri.conf.json         # Tauri window & bundle configuration
    ├── capabilities/           # Tauri v2 capability permissions
    └── src/
        ├── lib.rs              # Tauri commands, system tray, drop zone & background monitor loop
        ├── activity.rs         # Activity detector (2s typing, SMTC media, recycle bin, windows)
        ├── audio_beat.rs       # WASAPI loopback real-time audio beat & 5-band equalizer
        ├── notifications.rs    # Windows notification database watcher & toast suppression
        ├── watcher.rs          # Download/process watcher & smart clipboard hints
        ├── updater.rs          # GitHub Releases 1-click auto-updater
        ├── win_monitor.rs      # Cursor position, idle time, fullscreen check, autostart
        └── storage.rs          # Settings, achievements & custom skins in %APPDATA%
```

---

## Local Data Storage

All settings and custom skins are stored locally in:

```text
%APPDATA%\com.vaban.pixel-pal\
├── settings.json   # App preferences & saved window position
└── skins\          # Imported custom .json skins
```

---

## Privacy

- **100% local** — Pixel Pal makes zero network requests.
- Typing detection only checks anonymous key-press transitions via `GetAsyncKeyState` to trigger the keyboard animation — no keystrokes or text are ever logged, stored, or inspected.

---

## License

MIT
