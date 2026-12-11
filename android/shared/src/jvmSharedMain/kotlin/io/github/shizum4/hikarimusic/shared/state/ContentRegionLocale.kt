package io.github.shizum4.hikarimusic.shared.state

import io.github.shizum4.hikarimusic.shared.settings.Settings
import java.util.Locale

internal actual val platformCountryCodes: Set<String> by lazy { Locale.getISOCountries().toSet() }

internal actual val platformContentLanguageCodes: Set<String> by lazy {
    Locale.getISOLanguages().toSet() + Locale.getAvailableLocales().map(Locale::toLanguageTag)
}

internal actual fun canonicalLanguageTag(tag: String): String = Locale.forLanguageTag(tag).toLanguageTag()

fun GlobalYouTube.applyContentRegion(
    contentCountry: String,
    contentLanguage: String,
    systemLocale: Locale,
    settings: Settings = Settings.shared,
) {
    applyContentRegion(
        contentCountry = contentCountry,
        contentLanguage = contentLanguage,
        systemCountry = closestContentCountry(systemLocale),
        systemLanguage = systemLocale.toLanguageTag(),
        settings = settings,
    )
}

internal expect fun closestContentCountry(locale: Locale): String
