# Pixel Pal — Agent Guide

## Overview

Pixel Pal is a pure-native Rust Windows 10/11 desktop pixel companion (`pixel-pal`, Edition 2021) paired with an optional Android external-display companion app (`ru.vaban.pixelpal`).

- **Windows & macOS Desktop (`src/`, `src/macos/`):** Pure Win32 + Direct2D/DirectWrite on Windows and Cocoa + CoreGraphics (`src/macos/`) on macOS, sharing core logic (`companion.rs`, `pointer.rs`, `skin_engine.rs`, `sound.rs`, `settings_ui.rs`, etc.), plus a lazy-created `egui 0.34` + `egui_software_backend` Settings/Studio window (no WebView2, no Node.js, no async runtime).
- **Android External Display (`android/`):** Kotlin 2.1.20 + Jetpack Compose (Material 3), AGP 8.9.1, `minSdk = 24`, `compileSdk`/`targetSdk = 35`, Java 17. Streams pixel frames, state, Hub data, and 8-bit SFX over local Wi-Fi.
- **Installer (`installer/`):** User-level NSIS installer (`pixel-pal.nsi`) installing to `$LOCALAPPDATA\Pixel Pal`.

## Critical Rules & Gotchas

- **Windows & macOS parity (MANDATORY):** Every feature, fix, input handler, UI change, or platform behavior MUST be implemented for BOTH Windows (`src/main.rs`, `src/activity.rs`, `src/win_monitor.rs`, etc.) AND macOS (`src/macos/mod.rs`, `src/macos/native.m`, `src/macos/*.rs`). Prefer putting logic in shared cross-platform modules (`companion.rs`, `pointer.rs`, `skin_engine.rs`, `sound.rs`), and always audit `src/macos/` whenever touching platform-specific code so Windows and macOS never drift out of sync or break macOS CI.
- **Win32 `APP` `RefCell` re-entrancy:** `src/main.rs` stores `AppRuntime` in `thread_local! static APP: RefCell<Option<AppRuntime>>`. Always drop `APP.borrow_mut()` before entering modal Win32 loops (`TrackPopupMenu`, `rfd` dialogs) and guard re-entrant window messages to avoid `BorrowMutError` panics.
- **User data path is frozen for v1.x/v2.x compatibility:** `src/storage.rs` stores `settings.json`, `skins/*.json`, `achievements.json`, and `daily_stats.json` in `%APPDATA%\com.vaban.pixel-pal`. Keep `AppSettings` JSON `#[serde(rename_all = "camelCase")]` and give every new field a `#[serde(default)]` so existing user configs deserialize cleanly.
- **Built-in skins are compiled into the binary:** `src/skins.rs` embeds `skins/*.json` via `include_str!`. Changing any built-in skin JSON requires a Rust rebuild.
- **`egui_software_backend` dynamic textures:** In `src/settings_ui.rs`, allocate a fresh texture handle per animated preview frame (e.g. Skin Studio) so the software renderer does not serve a stale cached texture.
- **Updater asset contract:** `src/updater.rs` queries `https://api.github.com/repos/vaban-ru/pixel-pal/releases/latest` and downloads only an asset named `pixel-pal.exe` (case-insensitive) from `https://github.com/vaban-ru/pixel-pal/releases/download/`. Do not rename the portable release asset.
- **File metadata must match:** `ProductName` (`Pixel Pal`) and `ProductVersion` have to be identical in `pixel-pal.exe` (`build.rs`) and the installer (`VIAddVersionKey` in `installer/pixel-pal.nsi`).
- **Version alignment across targets:** When cutting a release, keep versions in sync across `Cargo.toml` (`package.version`), `installer/pixel-pal.nsi` (`VERSION` default), and `android/app/build.gradle.kts` (`versionCode` / `versionName`).
- **Android Gradle wrapper:** `android/` contains `gradle/wrapper/gradle-wrapper.properties` but no `gradlew.bat`; build with system `gradle` or Android Studio (JDK 17+, Android SDK 35). Note `android/app/build.gradle.kts` currently uses `debug` signingConfig and `isMinifyEnabled = false` for `release`.
- **Untracked local files:** Do not commit `.codex-attachments/`, `onyx-probe.json`, `*.apk`, or `android/local.properties`.

## Repository Structure

- `src/` — Windows Rust application:
  - `main.rs` — Win32 entry point, layered windows (`PixelPalNativeMain`, `PixelPalNativeHud`, `PixelPalNativeRadial`), tray menu, OLE drag-and-drop to Recycle Bin, timer loop.
  - `companion.rs` — Pet state machine, throw-bounce physics, speech bubbles, Pixel Hub, mini-player, hit-testing.
  - `d2d.rs` — Direct2D/DirectWrite + layered surface renderer.
  - `skin_engine.rs`, `skins.rs`, `activity_sprites.rs` — Sprite compiler/renderer, built-in & custom skins, activity prop overlays.
  - `settings_ui.rs` — Lazy-created Win32 + `egui` Settings & Skin Studio window (releases memory when closed).
  - `screenshot.rs`, `screenshot_ui.rs` — Monitor/region capture and annotation overlay.
  - `radial_menu.rs` — Hover semi-radial quick-action menu.
  - `remote_display.rs` — Pure-std + `tungstenite` WebSocket server (TCP `47831`) and UDP LAN discovery (`47832`) for the Android display.
  - `activity.rs`, `watcher.rs`, `win_monitor.rs`, `notifications.rs`, `audio_beat.rs`, `sys_monitor.rs`, `sys_monitor_fmt.rs` — Window/activity/media/audio/notification/clipboard/system-metrics monitors.
  - `storage.rs`, `daily_stats.rs`, `achievements.rs`, `events.rs`, `i18n.rs`, `sound.rs`, `updater.rs` — Persistence, RU/EN strings, 8-bit synth SFX, GitHub self-updater.
- `skins/` — 10 built-in character definitions registered in `src/skins.rs`. Keep the `pal-` prefix for the five former custom skins to preserve existing user imports.
- `android/app/src/main/java/ru/vaban/pixelpal/` — Android companion app (`MainActivity.kt`, `net/` LAN discovery & WS client, `ui/` Compose screens/sheets/strings, `audio/` chiptune synth, `data/`, `model/`).
- `installer/pixel-pal.nsi` — NSIS Windows installer script.
- `site/` — Landing page (`https://pixel-pal.win`, Vite + TypeScript, local untracked folder; `npm run build` extracts versions/skins/props from `Cargo.toml`, `android/app/build.gradle.kts`, `skins/`, and `src/activity_sprites.rs`).
- `.github/workflows/build.yml` — CI: tests, exe, installer, draft release on `v*` tags.
- `PRIVACY.md` — RU/EN privacy policy, linked from both READMEs and release notes.
- `icons/` & `assets/` — App icons (`icon.ico` embedded via `build.rs` + `app.manifest`) and README visuals.
- `target/`, `android/build/`, `android/app/build/`, `android/.gradle/` — Generated build outputs (gitignored).

## Environment & Commands

**Prerequisites:**
- Windows 10/11, Rust MSVC toolchain (`rustc` / `cargo`), Visual Studio C++ Build Tools.
- Optional: NSIS (`makensis`) for building the Windows installer.
- Optional (Android): JDK 17+, Android SDK 35, Gradle or Android Studio, and `android/local.properties` with `sdk.dir`.

**Desktop (PowerShell, repo root):**
```powershell
cargo check                # Fast type/compile check
cargo test                 # Run unit tests (activity, companion, screenshot, screenshot_ui, sys_monitor)
cargo run --release        # Run native release build
cargo build --release      # Build target/release/pixel-pal.exe (LTO thin, stripped)
```

**Windows Installer (local check only, after `cargo build --release`; release files come from CI):**
```powershell
# `makensis` is not in PATH on this machine; use the local Tauri NSIS install directly
# (never run a recursive search across `C:\Program Files*`):
$makensis = "$env:LOCALAPPDATA\tauri\NSIS-3.13\makensis.exe"
& $makensis /DVERSION=2.1.2 installer/pixel-pal.nsi
# Outputs: target/release/Pixel-Pal_<VERSION>_x64-setup.exe
```

**Android Companion (`android/`):**
```powershell
# `gradle` is not in PATH; use the cached Gradle wrapper distribution directly:
$gradle = (Get-ChildItem "$env:USERPROFILE\.gradle\wrapper\dists\*\*\*\bin\gradle.bat" | Select-Object -First 1).FullName
& $gradle -p android assembleDebug
& $gradle -p android assembleRelease
# Built release APK: android/app/build/outputs/apk/release/app-release.apk
# When Android did not change in a desktop patch release, reuse that APK as
# Pixel-Pal-Display_<ANDROID_VERSION>.apk (copy to scratch before `gh release upload`, do not leave *.apk in repo root).
```

## Architecture & Domain Rules

- **Concurrency model:** No Tokio or async runtime. Background monitors and `remote_display.rs` use `std::thread` and communicate with the UI thread through `events::EventBus` (`mpsc` channel + `PostMessageW(..., WM_APP_EVENT, ...)`).
- **Localization:** Every user-facing string must be added for both Russian (`ru`, default) and English (`en`) in `src/i18n.rs` (Windows) and `android/app/src/main/java/ru/vaban/pixelpal/ui/Strings.kt` (Android).
- **Remote display protocol (`PROTOCOL_VERSION = 1`):** Keep `src/remote_display.rs` and Android `PixelPalClient.kt` / `Models.kt` in lockstep (TCP `47831` WebSocket, UDP `47832` discovery, binary frame header `0x01` + flags + zlib-compressed `180x158` RGBA, JSON state/Hub/SFX messages, QR/6-digit PIN + persistent token auth).
- **Privacy constraints:** Never record keystrokes (typing monitor tracks cadence only). Keep all companion traffic strictly on local LAN; the only outbound internet call is the GitHub Releases check/download in `src/updater.rs`. Any change to network traffic or stored data must also be reflected in `PRIVACY.md` (both languages).

## Minimum Validation Before Finishing

1. Run `cargo test` for any Rust change.
2. Run `cargo build --release` before shipping or when touching `build.rs`, `app.manifest`, `skins/*.json`, or release-only code (`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`).
3. Run `gradle -p android assembleDebug` (or build in Android Studio) for any change under `android/`.

## Commit & Release Guidelines

- Follow existing history: short imperative subjects (`Add ...`, `Persist ...`, `Release vX.Y.Z: ...`) or scoped conventional prefixes (`fix(settings): ...`, `docs(release): ...`).
- GitHub Releases publish `Pixel-Pal_<VERSION>_x64-setup.exe`, `pixel-pal.exe`, and `Pixel-Pal-Display_<VERSION>.apk`.

### Release process

- Major/minor releases (`vX.Y.0`) use fantasy villain codenames, with the release title in English (e.g. `Pixel Pal v2.3.0 — Sauron`); patch releases use `Pixel Pal vX.Y.Z`.
- Windows and macOS release files come from GitHub Actions (`build.yml`).

1. Bump versions (see "Version alignment"), run the validation above, commit `Release vX.Y.Z: ...`, tag `vX.Y.Z`, and push both together: `git tag vX.Y.Z` then `git push origin main vX.Y.Z`. The tag must equal `v` + the `Cargo.toml` version or CI fails. (`build.yml` skips the duplicate `main` run for `Release v...` commits so CI builds once on the tag.)
2. CI builds `pixel-pal.exe`, the Windows installer, and `Pixel-Pal.dmg` and creates a **draft** release. Do not run `gh release create` yourself: if a release for the tag already exists, CI skips it and its files are not attached.
3. Attach the APK, built locally because it is signed with this machine's debug key (a CI build would have another key and could not update installed apps): `gh release upload vX.Y.Z <scratch>/Pixel-Pal-Display_<ANDROID_VERSION>.apk`.
4. Write the notes with `gh release edit vX.Y.Z --notes-file <file>`. Every release, including patches, must have complete bilingual Markdown notes. Start with `## English`, then `## Русский`. Cover the same changes, fixes, limitations, migration steps and installation instructions in both sections. Preserve exact filenames, platform requirements, shortcut keys, links and separately versioned Android APKs. Finish with one shared [Политика конфиденциальности / Privacy policy](https://github.com/vaban-ru/pixel-pal/blob/main/PRIVACY.md) link. Before publishing, read the draft back from GitHub and check both languages, Markdown rendering and filenames against the attached assets.
5. Publish only after the user approves: `gh release edit vX.Y.Z --draft=false --latest`. The in-app updater sees the release from this moment.
6. Rebuild and deploy the landing page (`https://pixel-pal.win`) after publishing:
   - Run `npm run build` inside `site/` (updates `site/src/generated/meta.json` with the new desktop & Android versions and regenerates `site/dist/`).
   - Deploy `site/dist/` to `root@91.107.123.152:/var/www/html/pixel-pal.win/` (clearing old hashed files in `assets/` and setting `755`/`644` permissions) and verify the live site serves the new version.
