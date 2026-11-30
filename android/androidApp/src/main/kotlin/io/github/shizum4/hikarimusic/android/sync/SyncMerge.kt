/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.android.sync

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull

/** The protocol's last-writer-wins merge (`merge()` in protocol/check.py, docs/SYNC.md). */
object SyncMerge {
    private const val HISTORY_LIMIT = 5000
    private val LIKE_KINDS = listOf("songs", "albums", "playlists", "artists")

    fun merge(
        left: JsonObject,
        right: JsonObject,
    ): JsonObject {
        val events = LinkedHashMap<String, JsonObject>()
        for (event in left.array("history") + right.array("history")) {
            val entry = event.jsonObject
            val id = entry.getValue("id").jsonPrimitive.content
            events[id] = events[id]?.let { winner(it, entry) } ?: entry
        }
        val history =
            events.entries
                .sortedWith(compareByDescending<Map.Entry<String, JsonObject>> { it.value.at() }.thenByDescending { it.key })
                .take(HISTORY_LIMIT)
                .map { it.value }
        val likes = left.obj("likes")
        val otherLikes = right.obj("likes")
        return JsonObject(
            linkedMapOf(
                "v" to JsonPrimitive(1),
                "profile" to winner(left.obj("profile"), right.obj("profile")),
                "likes" to JsonObject(LIKE_KINDS.associateWith { mergeMap(likes.obj(it), otherLikes.obj(it)) }),
                "playlists" to mergeMap(left.obj("playlists"), right.obj("playlists")),
                "history" to JsonArray(history),
                "downloads" to mergeMap(left.obj("downloads"), right.obj("downloads")),
                "settings" to mergeMap(left.obj("settings"), right.obj("settings")),
            ),
        )
    }

    fun winner(
        left: JsonObject,
        right: JsonObject,
    ): JsonObject {
        val order =
            compareValues(left.at(), right.at()).takeIf { it != 0 }
                ?: compareValues(left.isTombstone(), right.isTombstone()).takeIf { it != 0 }
                ?: compareBytes(canonical(left).encodeToByteArray(), canonical(right).encodeToByteArray())
        return if (order < 0) right else left
    }

    fun JsonObject.isTombstone(): Boolean = (this["deleted"] as? JsonPrimitive)?.booleanOrNull == true

    fun JsonObject.at(): Long = (this["at"] as? JsonPrimitive)?.longOrNull ?: 0L

    /** Keys sorted, compact, non-ASCII left as is: Python's `json.dumps(sort_keys=True, separators=(",", ":"), ensure_ascii=False)`. */
    fun canonical(element: JsonElement): String =
        when (element) {
            is JsonObject -> element.entries.sortedBy { it.key }.joinToString(",", "{", "}") { (key, value) -> JsonPrimitive(key).toString() + ":" + canonical(value) }
            is JsonArray -> element.joinToString(",", "[", "]") { canonical(it) }
            JsonNull -> "null"
            is JsonPrimitive -> element.toString()
        }

    private fun mergeMap(
        left: JsonObject,
        right: JsonObject,
    ): JsonObject {
        val merged = LinkedHashMap(left)
        for ((key, entry) in right) {
            merged[key] = merged[key]?.let { winner(it.jsonObject, entry.jsonObject) } ?: entry
        }
        return JsonObject(merged)
    }

    private fun compareBytes(
        a: ByteArray,
        b: ByteArray,
    ): Int {
        for (i in 0 until minOf(a.size, b.size)) {
            val diff = (a[i].toInt() and 0xff) - (b[i].toInt() and 0xff)
            if (diff != 0) return diff
        }
        return a.size - b.size
    }

    private fun JsonObject.obj(key: String): JsonObject = this[key]?.jsonObject ?: JsonObject(emptyMap())

    private fun JsonObject.array(key: String): List<JsonElement> = this[key]?.jsonArray.orEmpty()
}
