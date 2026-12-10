import type { AppLanguage } from "./types";

export const UI_STRINGS = {
  ru: {
    brandSub: "Панель управления",
    navSkins: "Скины и промпт",
    navBreaks: "Перерывы",
    navNotifications: "Уведомления",
    navSystem: "Экран и система",
    navAchievements: "Ачивки и фишки",
    navUpdates: "Обновления",
    updatesSubtitle: "Проверка новых версий Pixel Pal на GitHub и автоматическое обновление в один клик.",
    dndLabel: "Не беспокоить",
    themeSystem: "Тема: как в системе",
    themeDark: "Тема: тёмная",
    themeLight: "Тема: светлая",
    langButton: "Язык: Русский",

    // Skins tab
    skinsTitle: "Скины",
    skinsSubtitle:
      "Выбери персонажа или создай нового через любую нейросеть по готовому промпту.",
    studioTitle: "Создать или загрузить скин",
    studioSubtitle:
      "Скопируй промпт → отправь в нейросеть с описанием или картинкой → вставь JSON ниже.",
    btnCopyPrompt: "Скопировать промпт",
    btnUploadJson: "Загрузить .json",
    skinJsonPlaceholder:
      "Вставь сюда JSON скина (поддерживаются companion-skin/1 и chip-skin/1)...",
    btnSaveSkin: "Сохранить и применить",
    skinMetaBuiltin: "Встроенный",
    skinMetaCustom: "Пользовательский",
    skinDeleteTitle: "Удалить скин",
    skinExportTitle: "Поделиться (.json)",
    toastSkinExported: (name: string) => `Скин «${name}» выгружен в .json`,
    deleteModalTitle: "Удалить скин?",
    deleteModalDesc: (name: string) =>
      `Скин «${name}» будет удалён без возможности восстановления.`,
    btnCancel: "Отмена",
    btnDelete: "Удалить",

    // Breaks tab
    breaksTitle: "Напоминания о перерывах",
    breaksSubtitle:
      "Таймер учитывает реальную активность за ПК. Если ты отошёл от клавиатуры и мыши, он сбросится сам.",
    breaksCardTitle: "Параметры таймера",
    breakIntervalLabel: "Напоминать встать через (минут)",
    idleResetLabel: "Считать, что я отошёл, при простое (минут)",
    escalateAfterLabel: "Переходить в настойчивый режим при игноре (минут)",
    soundTitle: "Звуковые сигналы",
    soundDesc: "Сигнал при напоминании, уведомлениях и клике",
    testCardTitle: "Проверка",
    btnTestBreak: "Мягкое напоминание",
    btnTestEscalate: "Настойчивый режим",
    btnResetTimer: "Сбросить таймер",

    // Notifications tab
    notifTitle: "Уведомления Windows",
    notifSubtitle:
      "Компаньон отслеживает системные уведомления (Telegram, почта, браузер, система) и кратко показывает их в облачке.",
    notifCardTitle: "Обработка уведомлений",
    notifEnabledTitle: "Реагировать на уведомления Windows",
    notifEnabledDesc: "Эмоция + облачко с названием приложения и текстом",
    replaceToastsTitle: "Заменять всплывающие баннеры Windows",
    replaceToastsDesc:
      "Скрывает стандартные тосты Windows, чтобы уведомления показывал только Pixel Pal (восстанавливаются при выходе)",
    notifDurationLabel: "Сколько секунд показывать облачко",
    notifGroupLabel: "Окно анти-спам группировки (секунд)",
    ignoredAppsLabel: "Игнорируемые приложения (через запятую)",
    ignoredAppsPlaceholder: "Например: Discord, Steam, Outlook",
    btnTestNotif: "Проверить уведомление",

    // System tab
    systemTitle: "Экран и система",
    systemSubtitle:
      "Компаньона можно перетаскивать мышкой в любое место и менять размер через Ctrl + колесо мыши.",
    systemCardTitle: "Отображение и поведение",
    scaleLabel: "Размер компаньона",
    bubbleFontLabel: "Размер шрифта в облачке",
    opacityLabel: "Непрозрачность",
    followCursorTitle: "Следить зрачками за курсором",
    followCursorDesc: "Глаза плавно поворачиваются в сторону мыши по всему экрану",
    hideFsTitle: "Автоскрытие в полноэкранных играх и видео",
    hideFsDesc: "Прячется, пока открыто полноэкранное приложение",
    autostartTitle: "Запускать вместе с Windows",
    autostartDesc: "Добавляет Pixel Pal в автозагрузку текущего пользователя",
    btnResetPos: "Вернуть в центр экрана",

    // Updates card
    updatesCardTitle: "Обновления",
    updatesVersionLabel: "Текущая версия",
    autoUpdateTitle: "Автопроверка обновлений при запуске",
    autoUpdateDesc: "Автоматически проверять новые релизы на GitHub",
    btnCheckUpdates: "Проверить обновления",
    btnCheckingUpdates: "Проверяю...",
    btnInstallUpdate: "Скачать и установить",
    btnInstallingUpdate: "Скачиваю обновление...",
    updateUpToDate: "Установлена последняя версия",
    updateAvailable: (ver: string) => `Доступна новая версия v${ver}!`,
    updateError: "Не удалось проверить обновления",
    updateBubbleBadge: "Обновление",
    btnUpdateNow: "Обновить",
    btnUpdateLater: "Позже",

    // Units & Toasts
    unitMin: "мин",
    unitSec: "сек",
    toastPromptCopied: "Промпт скопирован в буфер обмена",
    toastCopyError: "Не удалось скопировать",
    toastSkinSaved: "Скин сохранён и применён",
    toastSkinDeleted: "Скин удалён",
    toastTimerReset: "Таймер перерыва сброшен",
    toastPosReset: "Компаньон возвращён в центр экрана",
    toastSaveError: "Ошибка сохранения",
    validationOk: "Скин валиден и готов к сохранению.",

    // Companion window UI & bubbles
    gearTooltip: "Настройки (ПКМ)",
    closeTooltip: "Закрыть",
    btnBreakDone: "Отошёл",
    btnBreakSnooze: "+10 мин",
    breakBadgeSoft: "Пора размяться",
    breakBadgeEscalated: "Хватит сидеть!",
    breakTextSoft: (mins: number) =>
      `Прошло ${mins} мин. Встань из-за компа, потянись и дай глазам отдохнуть!`,
    breakTextEscalated:
      "Ты сидишь уже слишком долго! Встань хотя бы на пару минут — спина скажет спасибо.",
    returnBadge: "О, вернулся",
    returnText: "Ну наконец-то размялся. Таймер сбросил.",
    snoozeText: "Хорошо, напомню через 10 минут!",
    timerResetBubble: "Таймер перерыва сброшен!",
    notifFallback: "Новое уведомление",
    cleaningBadge: "Уборка",
    vibecodingBadge: "Вайбкодинг",

    pokePhrases: [
      "Руки убери, я занят.",
      "Чё тыкаешь? Я тебе не кнопка.",
      "О, опять кликать начал. Работать не пробовал?",
      "Да-да, очень смешно. Ещё раз ткнёшь — обижусь.",
      "Хватит меня трогать, пиксели сотрёшь.",
      "Серьёзно? Из всех окон ты решил потыкать в меня?",
      "Отстань, я тут вообще-то занят делом.",
      "Осторожнее, терпение у меня не бесконечное.",
      "Ты меня проверяешь на прочность или просто скучаешь?",
      "Ладно, потыкал — и хватит. Иди работай.",
      "Меня не нажимать надо, а задачи закрывать.",
      "Вот прям сейчас тебе срочно надо было на меня нажать, да?",
    ],
    cleaningPhrases: [
      "Опять хлам выкинул? Ладно, подмету...",
      "Убираюсь за тобой. Как обычно.",
      "Чистота сама себя не наведёт, да?",
    ],
    vibecodingPhrases: [
      "О, вайбкодим? Только промпт нормально напиши.",
      "Опять нейросеть за тебя работает? Уважаю.",
      "Харнес открыт — можно попить кофе и посмотреть.",
      "Вайбкодинг пошёл. Главное потом проверить, чё оно нагенерило.",
    ],

    // New features (v1.4)
    achievementsTitle: "Ачивки и аксессуары",
    achievementsSubtitle:
      "Открывай пиксельные аксессуары за привычки за ПК и надевай их поверх любого скина.",
    featuresCardTitle: "Умные фишки",
    miniPlayerTitle: "Мини-плеер при наведении",
    miniPlayerDesc: "Показывает название трека и кнопки ⏮ ⏯ ⏭ при наведении на помощника",
    audioReactiveTitle: "Реакция на реальный бит музыки",
    audioReactiveDesc: "Помощник прыгает в такт системному звуку и рисует пиксельный эквалайзер",
    dropToTrashTitle: "Корзина по перетаскиванию (Drop Zone)",
    dropToTrashDesc: "Перетащи файл на помощника, чтобы отправить его в Корзину (а .json — примерить скин)",
    watcherTitle: "Караульный загрузок и процессов",
    watcherDesc: "Следит за долгими загрузками и тяжёлыми процессами (FFmpeg, Blender, Cargo и др.)",
    clipboardHelperTitle: "Подсказки для буфера обмена",
    clipboardHelperDesc: "Показывает цвет при копировании #HEX и дату при копировании Unix timestamp",
    accNone: "Без аксессуара",
    accEquip: "Надеть",
    accEquipped: "Надето",
    accLocked: "Закрыто",
    toastAccessoryEquipped: (name: string) => `Аксессуар «${name}» надет`,
    toastAccessoryRemoved: "Аксессуар снят",
    dropSkinBadge: "Примерка скина",
    dropSkinText: (name: string) => `О, новый прикид «${name}»! Сохранить?`,
    dropSkinInvalid: "Этот .json не похож на скин Pixel Pal.",
    btnDropSave: "Сохранить",
    btnDropCancel: "Отмена",
    dropTrashConfirmBadge: "Удаление",
    dropTrashConfirmOne: (name: string) => `Отправить «${name}» в Корзину?`,
    dropTrashConfirmMany: (count: number) => `Отправить ${count} файл(ов) в Корзину?`,
    btnDropTrashConfirm: "В корзину",
    dropTrashBadge: "Ням!",
    dropTrashOne: (name: string) => `Съел «${name}» и отправил в Корзину.`,
    dropTrashMany: (count: number) => `Съел ${count} файл(ов) и отправил в Корзину.`,
    watcherDownloadDone: (name: string) => `Докачалось: ${name}!`,
    watcherProcessDone: (name: string) => `Готово! ${name} завершил работу.`,
    watcherBadge: "Караульный",
    clipColorBadge: "Цвет",
    clipTimestampBadge: "Timestamp",
    achievementBadge: "Достижение!",
    achievementUnlocked: (title: string, acc: string) =>
      `🏆 «${title}» — открыт аксессуар: ${acc}!`,
    audioSpikeText: "Ой! Громко!",
  },

  en: {
    brandSub: "Control Panel",
    navSkins: "Skins & Prompt",
    navBreaks: "Break Reminders",
    navNotifications: "Notifications",
    navSystem: "Display & System",
    navAchievements: "Achievements & Extras",
    navUpdates: "Updates",
    updatesSubtitle: "Check GitHub Releases for new versions of Pixel Pal and update in one click.",
    dndLabel: "Do Not Disturb",
    themeSystem: "Theme: System",
    themeDark: "Theme: Dark",
    themeLight: "Theme: Light",
    langButton: "Language: English",

    // Skins tab
    skinsTitle: "Skins",
    skinsSubtitle:
      "Pick a character or generate a brand-new one with any AI using the built-in prompt.",
    studioTitle: "Create or Import Skin",
    studioSubtitle:
      "Copy the prompt → send it to an AI with your description or image → paste the JSON below.",
    btnCopyPrompt: "Copy Prompt",
    btnUploadJson: "Load .json",
    skinJsonPlaceholder:
      "Paste skin JSON here (supports companion-skin/1 and chip-skin/1)...",
    btnSaveSkin: "Save & Apply",
    skinMetaBuiltin: "Built-in",
    skinMetaCustom: "Custom",
    skinDeleteTitle: "Delete skin",
    skinExportTitle: "Export / Share (.json)",
    toastSkinExported: (name: string) => `Exported «${name}» as .json`,
    deleteModalTitle: "Delete skin?",
    deleteModalDesc: (name: string) =>
      `Skin «${name}» will be permanently deleted.`,
    btnCancel: "Cancel",
    btnDelete: "Delete",

    // Breaks tab
    breaksTitle: "Break Reminders",
    breaksSubtitle:
      "Tracks real active PC time. Stepping away from keyboard and mouse automatically resets the timer.",
    breaksCardTitle: "Timer Settings",
    breakIntervalLabel: "Remind to take a break after (minutes)",
    idleResetLabel: "Consider me away after idle (minutes)",
    escalateAfterLabel: "Escalate if ignored for (minutes)",
    soundTitle: "Sound effects",
    soundDesc: "Play a subtle sound for reminders, notifications, and clicks",
    testCardTitle: "Test",
    btnTestBreak: "Soft reminder",
    btnTestEscalate: "Escalated mode",
    btnResetTimer: "Reset timer",

    // Notifications tab
    notifTitle: "Windows Notifications",
    notifSubtitle:
      "Pixel Pal watches system notifications (Telegram, mail, browser, OS) and previews them in a speech bubble.",
    notifCardTitle: "Notification Handling",
    notifEnabledTitle: "React to Windows notifications",
    notifEnabledDesc: "Show an expression and bubble with app name and message",
    replaceToastsTitle: "Replace native Windows toast popups",
    replaceToastsDesc:
      "Hides Windows popup banners so only Pixel Pal displays them (restored automatically on exit)",
    notifDurationLabel: "Bubble display duration (seconds)",
    notifGroupLabel: "Anti-spam grouping window (seconds)",
    ignoredAppsLabel: "Ignored apps (comma-separated)",
    ignoredAppsPlaceholder: "e.g. Discord, Steam, Outlook",
    btnTestNotif: "Test notification",

    // System tab
    systemTitle: "Display & System",
    systemSubtitle:
      "Drag Pixel Pal anywhere on screen and resize smoothly with Ctrl + Mouse Wheel.",
    systemCardTitle: "Appearance & Behavior",
    scaleLabel: "Companion size",
    bubbleFontLabel: "Bubble font size",
    opacityLabel: "Opacity",
    followCursorTitle: "Track cursor with eyes",
    followCursorDesc: "Pupils smoothly follow your mouse pointer across the screen",
    hideFsTitle: "Auto-hide in fullscreen games & videos",
    hideFsDesc: "Hides automatically while a fullscreen app is active",
    autostartTitle: "Start with Windows",
    autostartDesc: "Adds Pixel Pal to current user startup",
    btnResetPos: "Reset to screen center",

    // Updates card
    updatesCardTitle: "Updates",
    updatesVersionLabel: "Current version",
    autoUpdateTitle: "Auto-check for updates on startup",
    autoUpdateDesc: "Automatically check GitHub Releases for new versions",
    btnCheckUpdates: "Check for updates",
    btnCheckingUpdates: "Checking...",
    btnInstallUpdate: "Download & Install",
    btnInstallingUpdate: "Downloading update...",
    updateUpToDate: "You are on the latest version",
    updateAvailable: (ver: string) => `New version v${ver} is available!`,
    updateError: "Failed to check for updates",
    updateBubbleBadge: "Update",
    btnUpdateNow: "Update",
    btnUpdateLater: "Later",

    // Units & Toasts
    unitMin: "min",
    unitSec: "sec",
    toastPromptCopied: "Prompt copied to clipboard",
    toastCopyError: "Failed to copy",
    toastSkinSaved: "Skin saved and applied",
    toastSkinDeleted: "Skin deleted",
    toastTimerReset: "Break timer reset",
    toastPosReset: "Companion moved to screen center",
    toastSaveError: "Save error",
    validationOk: "Skin JSON is valid and ready to save.",

    // Companion window UI & bubbles
    gearTooltip: "Settings (Right-click)",
    closeTooltip: "Close",
    btnBreakDone: "Took a break",
    btnBreakSnooze: "+10 min",
    breakBadgeSoft: "Break time",
    breakBadgeEscalated: "Get up already!",
    breakTextSoft: (mins: number) =>
      `${mins} min passed. Stand up, stretch, and rest your eyes!`,
    breakTextEscalated:
      "You've been sitting way too long! Stand up for a couple minutes — your back will thank you.",
    returnBadge: "Welcome back",
    returnText: "Finally took a break. Timer reset.",
    snoozeText: "Fine, I'll remind you in 10 minutes.",
    timerResetBubble: "Break timer reset!",
    notifFallback: "New notification",
    cleaningBadge: "Cleaning",
    vibecodingBadge: "Vibecoding",

    pokePhrases: [
      "Hands off, I'm busy.",
      "Stop poking me. I'm not a button.",
      "Oh, clicking me again? Ever tried working?",
      "Yeah, hilarious. One more click and I'm ignoring you.",
      "Quit it, you're going to rub my pixels off.",
      "Seriously? Out of all your windows, you clicked me?",
      "Leave me alone, I'm supervising here.",
      "Careful, my patience isn't infinite.",
      "Are you stress-testing me or just procrastinating?",
      "Okay, you poked me. Now get back to work.",
      "Close some tasks instead of clicking my face.",
      "You really urgently needed to click me right now, huh?",
    ],
    cleaningPhrases: [
      "Tossing junk again? Fine, I'll sweep up...",
      "Cleaning up after you. As usual.",
      "Guess the mess won't sweep itself.",
    ],
    vibecodingPhrases: [
      "Oh, vibecoding? At least write a decent prompt.",
      "Letting the AI do the heavy lifting again? Respect.",
      "Harness is open — time to sip coffee and watch.",
      "Vibecoding mode on. Just remember to actually test it.",
    ],

    // New features (v1.4)
    achievementsTitle: "Achievements & Accessories",
    achievementsSubtitle:
      "Unlock pixel-art accessories through your daily PC habits and wear them on top of any skin.",
    featuresCardTitle: "Smart Features",
    miniPlayerTitle: "Hover Mini-Player",
    miniPlayerDesc: "Shows track title and ⏮ ⏯ ⏭ controls when hovering over the companion",
    audioReactiveTitle: "Real-Time Audio Beat & Equalizer",
    audioReactiveDesc: "Bounces to real system audio bass and draws a 5-bar pixel equalizer",
    dropToTrashTitle: "Drop Zone (Recycle Bin & Skins)",
    dropToTrashDesc: "Drop any file onto the companion to send it to Recycle Bin (or drop a .json skin to try it on)",
    watcherTitle: "Download & Process Watcher",
    watcherDesc: "Watches long browser downloads and heavy processes (FFmpeg, Blender, Cargo, etc.)",
    clipboardHelperTitle: "Smart Clipboard Hints",
    clipboardHelperDesc: "Shows a color swatch for copied #HEX codes and readable dates for Unix timestamps",
    accNone: "No accessory",
    accEquip: "Equip",
    accEquipped: "Equipped",
    accLocked: "Locked",
    toastAccessoryEquipped: (name: string) => `Equipped "${name}"`,
    toastAccessoryRemoved: "Accessory removed",
    dropSkinBadge: "Skin Try-On",
    dropSkinText: (name: string) => `Ooh, new look "${name}"! Keep it?`,
    dropSkinInvalid: "This .json doesn't look like a valid Pixel Pal skin.",
    btnDropSave: "Save",
    btnDropCancel: "Cancel",
    dropTrashConfirmBadge: "Confirm Delete",
    dropTrashConfirmOne: (name: string) => `Move "${name}" to Recycle Bin?`,
    dropTrashConfirmMany: (count: number) => `Move ${count} files to Recycle Bin?`,
    btnDropTrashConfirm: "Recycle",
    dropTrashBadge: "Nom!",
    dropTrashOne: (name: string) => `Ate "${name}" and tossed it into Recycle Bin.`,
    dropTrashMany: (count: number) => `Ate ${count} files and tossed them into Recycle Bin.`,
    watcherDownloadDone: (name: string) => `Download finished: ${name}!`,
    watcherProcessDone: (name: string) => `Done! ${name} has finished.`,
    watcherBadge: "Watcher",
    clipColorBadge: "Color",
    clipTimestampBadge: "Timestamp",
    achievementBadge: "Achievement!",
    achievementUnlocked: (title: string, acc: string) =>
      `🏆 "${title}" — unlocked: ${acc}!`,
    audioSpikeText: "Whoa! Loud!",
  },
} as const;

export function getStrings(lang: AppLanguage) {
  return UI_STRINGS[lang === "en" ? "en" : "ru"];
}

export const SKIN_PROMPT_EN = `You are creating a pixel-art skin for my desktop companion (Pixel Pal) in JSON format ("companion-skin/1").
Read my character description (or attached image) and return ONE valid skin JSON file (inside a \`\`\`json ... \`\`\` code block) ready to import into the app.

### Design guidelines
- The character can be anything: a movie/game/anime character, pet, robot, meme, or original idea.
- Draw a recognizable silhouette, distinctive head/ears/hair/mask shape, clean colors, and a crisp outline.
- Avoid generic circles unless the character is actually round.

### Technical specification ("companion-skin/1")
- Stage: 180x158 pixels, head centered at (0, 0). Transparent pixel is "." (dot).
- Base sprite "faceBase" (max 128x100 px) — body/head with anchor at head center.
- Eyes: "eyeL" (anchor at eye center) and "eyeR": { "mirror": "eyeL" }.
  - Default eye offset is (-33, -7) and (+33, -7), customizable via "layout": { "eyeOffset": [dx, dy], "mouthOffset": [0, my] }.
  - Eye frames in "eyeL.frames": "open", "wide", "half", "shut", "happy", "angry", "heart", "star", "sad", "glitch".
  - In "eyes.frames", specify "pupil": "auto" (with "box": [x0, y0, x1, y1] inside eyeL) or "pupil": null (for shut/happy/heart).
- Pupil: "pupil" with frames "S", "M", "L".
- Mouth: "mouth" with frames "neutral", "happy", "grin", "frown", "o", "talkA", "talkB".
- Palette "colors": up to 14 colors in "#RRGGBB" format. Every non-"." character in sprites must be declared in that sprite's "keys" and reference a color in "colors".
- Every row inside a sprite MUST have the exact same length!

Describe the character you want below:
`;
