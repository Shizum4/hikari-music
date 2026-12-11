package io.github.shizum4.hikarimusic.shared.state

import android.icu.util.ULocale
import java.util.Locale

private val servedRegionLocales by lazy {
    ULocale
        .getAvailableLocales()
        .map { ULocale.addLikelySubtags(ULocale.createCanonical(it.name)) }
        .filter { it.country in contentCountryCodes }
}

internal actual fun closestContentCountry(locale: Locale): String {
    val target = ULocale.addLikelySubtags(ULocale.createCanonical(ULocale.forLocale(locale).name))
    val region = locale.country.ifEmpty { target.country }
    if (region in contentCountryCodes) return region
    val sameLanguage = servedRegionLocales.filter { it.language == target.language }
    return sameLanguage
        .filter { it.script == target.script }
        .ifEmpty { sameLanguage }
        .minOfOrNull(ULocale::getCountry)
        ?: "US"
}
