package io.github.shizum4.hikarimusic.shared.backup

import io.github.shizum4.hikarimusic.shared.constants.ArtistNameAliasesJsonKey
import io.github.shizum4.hikarimusic.shared.settings.ArtistNameAliases
import io.github.shizum4.hikarimusic.shared.settings.PortableSetting
import io.github.shizum4.hikarimusic.shared.settings.PortableSettings
import io.github.shizum4.hikarimusic.shared.settings.SettingType
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json

fun PortableSettings?.withLegacyArtistNameAliases(serialized: String): PortableSettings {
    val aliases = ArtistNameAliases.deserialize(serialized)
    val settings = this ?: PortableSettings(entries = emptyList())
    return settings.copy(
        entries =
            settings.entries.filterNot { it.key == ArtistNameAliasesJsonKey } +
                PortableSetting(ArtistNameAliasesJsonKey, SettingType.STRING, Json.encodeToString(aliases)),
    )
}
