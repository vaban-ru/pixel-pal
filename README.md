<div align="center">

# Pixel Pal

**A tiny pixel-art buddy that lives on your Windows desktop and reacts to whatever you're doing**

**English** | [Русский](README.ru.md)

[![Release](https://img.shields.io/github/v/release/vaban-ru/pixel-pal?style=flat-square&color=50a8eb)](https://github.com/vaban-ru/pixel-pal/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/vaban-ru/pixel-pal/total?style=flat-square&color=5fc97c)](https://github.com/vaban-ru/pixel-pal/releases)
[![Platform](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D6?style=flat-square&logo=windows&logoColor=white)](https://github.com/vaban-ru/pixel-pal/releases/latest)
[![Android](https://img.shields.io/badge/Android-7.0%2B%20Display-3DDC84?style=flat-square&logo=android&logoColor=white)](#external-display-android)
[![License](https://img.shields.io/badge/License-MIT-a78bfa?style=flat-square)](#license)

<br />

![Pixel Pal Demo](assets/demo.gif)

</div>

Pixel Pal sits on top of your windows, follows your cursor with its eyes and keeps you company while you work. It notices when you code, listen to music, watch videos or hop on a call, and changes outfits and mood to match. It also reminds you to take breaks, shows your notifications, keeps your clipboard history, takes screenshots and tells you how your day went.

---

## What it can do

### It reacts to what you're doing

- **Coding with AI** (Cursor, Codex, Windsurf and others): puts on neon shades, brews coffee and makes dry remarks about your prompts.
- **Typing:** pulls out a little keyboard and taps along with you.
- **Music:** puts on headphones and bounces to the beat. Hover over it to get a mini player with play, pause and track switching.
- **Calls** in Discord, Zoom, Google Meet, Teams, Telegram: puts on a headset and stays quiet until you hang up.
- **Videos:** grabs 3D glasses and popcorn.
- **Games, chats, reading:** a gamepad, a chat bubble or a book.
- **Emptying the Recycle Bin:** sweeps up with a broom.
- **Your laptop and devices:** notices when you plug in the charger, when the battery is low, and when you connect a flash drive or headphones.

### It has its own life

- When you're idle, it plays little scenes: drinks coffee, chases a butterfly, juggles, reads, plays a handheld console or naps on a pillow.
- It notices your habits: running off from work to YouTube, long late-night sessions, frantic window switching.
- You can grab it and shake it until it gets dizzy, or throw it across the screen and watch it bounce.
- Poke it too often and it gets even. It might eat your cursor, run away, shrink, fake a blue screen or go on strike.
- It earns achievements for your habits and unlocks accessories: a crown, a halo, a top hat, gold headphones and more.

### It helps you out

- **Screenshots.** Press a hotkey (Alt + Shift + S by default), select an area or click to take the whole monitor. Then draw arrows, lines and freehand, add text, black out or pixelate private bits, and copy with Ctrl+C or save to a file. You can set your own hotkeys.
- **PC Monitor.** An optional pixel-art HUD above the pet showing live CPU, RAM, GPU, VRAM, disk I/O and free space, network speed, battery and uptime. Click-through and hides automatically whenever a speech bubble appears.
- **Break reminders.** It counts the time you actually spend at the PC and nudges you to stand up and stretch. Gently at first, then more insistently.
- **Daily summary.** At a time you choose, it tells you how long you worked and rested today. The full stats for the last few days are one right-click away.
- **Typing speed.** It measures how fast you type, keeps your records and cheers when you beat one.
- **Notifications.** Windows notifications show up as neat pixel speech bubbles. Click one to jump to the app.
- **Right-click menu.** Recent notifications, clipboard history, stats and typing records, all in one place.
- **Clipboard tips.** Copy a color code and it shows the color. Copy a math expression and it gives you the answer. It warns you about dangerous commands and looks away when you copy a password or a secret key.
- **Downloads and long tasks.** It keeps an eye on long downloads and heavy jobs and lets you know when they're done.
- **Quick cleanup.** Drop a file on the pet to send it to the Recycle Bin.

### Make it yours

- Pick one of the built-in characters, or create your own (see below).
- Stand it right on top of the taskbar, or put it anywhere on the screen. Resize it with Ctrl + mouse wheel.
- Russian and English, light and dark themes, Do Not Disturb mode, start with Windows, auto-hide in fullscreen games and videos.
- Updates install in one click from the settings.

---

## External Display (Android)

Have an old Android phone or tablet sitting on your desk? Turn it into a dedicated screen for Pixel Pal over local Wi-Fi — your buddy moves off your PC monitor and lives on the phone stand instead.

- **Quick pairing.** Open **Settings → External Display** on Windows, scan the QR code from the Android app (or pick your PC from the Wi-Fi list and enter the 6-digit PIN). After the first pair it reconnects automatically.
- **Display & sound modes.** Auto-hide the pet on Windows while the phone is connected, or show it on both screens. Play 8-bit sound effects on the PC, on the phone, or both.
- **Pixel-art desk UI.** Works in landscape and portrait with large touch buttons, a 5×7 pixel clock, PC Monitor HUD, Mini-Player, speech bubbles, and the Pixel Hub (notifications, clipboard history, stats, typing records). Tap the pet to poke it, or shake the phone to make it dizzy.
- **Always-on ready.** True black AMOLED theme, pixel-shift burn-in protection, night dimming (23:00–07:00 and when the PC sleeps), and optional auto-sleep when the PC goes offline.

Requires Android 7.0+ and the same Wi-Fi network as your PC.

---

## Characters

Pixel Pal comes with 5 characters: **Clawd**, **Robo-cube**, **Cyber Octopus**, **Friendly Ghost** and **Clippy**.

<div align="center">

![Pixel Pal Built-in Skins](assets/skins.png)

</div>

Want your own character, pet, game hero or mascot? An AI chatbot can draw one for you:

1. Open the settings (right-click the pet → **Settings**, or click the tray icon) and go to **Skins & Prompt**.
2. Click **Copy Prompt** and paste it into ChatGPT, Gemini or another AI chatbot, together with a description or a picture of your character.
3. Paste the answer back into Pixel Pal. You'll see an animated preview right away.
4. Click **Save & Apply**. To share a character with friends, click **↓** on its card and send them the file.

---

## Installation

Go to the [Releases](https://github.com/vaban-ru/pixel-pal/releases/latest) page and download one of:

- **`Pixel-Pal_x.y.z_x64-setup.exe`**: a regular installer (recommended).
- **`pixel-pal.exe`**: a portable version, no installation needed.
- **`Pixel-Pal-Display_x.y.z.apk`**: optional Android companion app for using a phone or tablet as an external desk display (Android 7.0+).

Works on Windows 10 and 11. Starting with v2.0.0, Pixel Pal is 100% pure native Rust (Direct2D / Win32, no WebView2 or browser runtime) — using ~16 MB RAM and 0 MB GPU VRAM in idle.

---

## Privacy

- Everything stays on your computer. The only time Pixel Pal goes online is to check GitHub for updates.
- The Android External Display connects directly to your PC over your local Wi-Fi network with PIN/token pairing — nothing goes through external servers.
- For typing it only notices *that* a key was pressed, never *which* one. Nothing you type is recorded.
- Screenshots go only where you send them: your clipboard or a file you choose.

---

## For developers

You'll need Windows 10/11, Rust (MSVC toolchain) and Visual Studio C++ Build Tools (Node.js is no longer required).

```bash
git clone https://github.com/vaban-ru/pixel-pal.git
cd pixel-pal
cargo run --release     # run native release build
cargo build --release   # build target/release/pixel-pal.exe
```

To build the Android companion app (`android/`), open it in Android Studio or run Gradle with JDK 17+ and Android SDK 35 (`gradle assembleRelease`).

---

## License

MIT
