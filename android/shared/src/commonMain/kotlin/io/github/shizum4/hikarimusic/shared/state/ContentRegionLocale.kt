package io.github.shizum4.hikarimusic.shared.state

internal expect val platformCountryCodes: Set<String>

internal expect val platformContentLanguageCodes: Set<String>

internal expect fun canonicalLanguageTag(tag: String): String
