package ru.vaban.pixelpal.ui

import java.util.Locale

fun tr(lang: String, ru: String, en: String): String {
    return if (lang.equals("en", ignoreCase = true)) en else ru
}

fun defaultAppLang(): String {
    return if (Locale.getDefault().language.equals("ru", ignoreCase = true)) "ru" else "en"
}
