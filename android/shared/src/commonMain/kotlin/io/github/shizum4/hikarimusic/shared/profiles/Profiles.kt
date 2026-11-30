/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.shared.profiles

import io.github.shizum4.hikarimusic.shared.settings.Settings
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

/** One person using the app on this device, like Hikari's people. [photo] is a file in the app's files dir, or "". */
@Serializable
data class Profile(
    val id: String,
    val name: String,
    val photo: String = "",
)

/**
 * The profiles on this device, stored in [Settings.hikariProfilesJson], and the one in use in
 * [Settings.currentProfileId]. There is always at least one: the first run creates it.
 */
object Profiles {
    private val json = Json { ignoreUnknownKeys = true }

    fun decode(text: String): List<Profile>? =
        if (text.isBlank()) emptyList() else runCatching { json.decodeFromString<List<Profile>>(text) }.getOrNull()

    fun encode(list: List<Profile>): String = json.encodeToString(list)

    /**
     * The list with a default profile added when there is none, and a current id that names one of them.
     * Unreadable JSON returns null so the caller never overwrites what it could not read.
     */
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

    /** First run: creates the default profile and picks it. Leaves storage alone when it cannot be read. */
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

    /** Adds a profile and switches to it; false when the stored list cannot be read (it is never overwritten then). */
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
