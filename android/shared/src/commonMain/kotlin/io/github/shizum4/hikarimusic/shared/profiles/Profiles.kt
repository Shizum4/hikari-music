
package io.github.shizum4.hikarimusic.shared.profiles

import io.github.shizum4.hikarimusic.shared.settings.Settings
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

@Serializable
data class Profile(
    val id: String,
    val name: String,
    val photo: String = "",
)

object Profiles {
    private val json = Json { ignoreUnknownKeys = true }

    fun decode(text: String): List<Profile>? =
        if (text.isBlank()) emptyList() else runCatching { json.decodeFromString<List<Profile>>(text) }.getOrNull()

    fun encode(list: List<Profile>): String = json.encodeToString(list)

    fun normalized(
        text: String,
        currentId: String,
        defaultName: String,
        newId: () -> String,
    ): Pair<List<Profile>, String>? {
        val list = decode(text) ?: return null
        val all = list.ifEmpty { listOf(Profile(newId(), defaultName)) }
        val current = currentId.takeIf { id -> all.any { it.id == id } } ?: all.first().id
        return all to current
    }

    @OptIn(ExperimentalUuidApi::class)
    fun newId(): String = Uuid.random().toString()

    fun ensureDefault(defaultName: String) {
        val settings = Settings.shared
        val (list, current) = normalized(settings.hikariProfilesJson, settings.currentProfileId, defaultName, ::newId) ?: return
        val text = encode(list)
        if (text != settings.hikariProfilesJson) settings.hikariProfilesJson = text
        if (current != settings.currentProfileId) settings.currentProfileId = current
    }

    fun all(): List<Profile> = decode(Settings.shared.hikariProfilesJson).orEmpty()

    fun current(): Profile? = all().let { list -> list.firstOrNull { it.id == Settings.shared.currentProfileId } ?: list.firstOrNull() }

    fun switchTo(id: String) {
        if (all().any { it.id == id }) Settings.shared.currentProfileId = id
    }

    fun add(profile: Profile): Boolean {
        val list = decode(Settings.shared.hikariProfilesJson) ?: return false
        Settings.shared.hikariProfilesJson = encode(list + profile)
        Settings.shared.currentProfileId = profile.id
        return true
    }

    fun update(profile: Profile) {
        val list = decode(Settings.shared.hikariProfilesJson) ?: return
        Settings.shared.hikariProfilesJson = encode(list.map { if (it.id == profile.id) profile else it })
    }
}
