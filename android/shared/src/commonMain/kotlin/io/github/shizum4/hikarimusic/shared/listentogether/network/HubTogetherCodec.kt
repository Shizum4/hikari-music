/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.shared.listentogether.network

import io.github.shizum4.hikarimusic.shared.soundcloud.SOUNDCLOUD_ID_PREFIX
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

/** A Listen Together frame from the hub (docs/SYNC.md, protocol/schema/together.json). */
sealed interface HubFrame {
    data class State(
        val track: TrackInfo,
        val position: Long,
        val playing: Boolean,
        val at: Long,
        val by: String,
    ) : HubFrame

    data class Queue(
        val tracks: List<TrackInfo>,
        val index: Int,
        val by: String,
    ) : HubFrame

    data class Welcome(
        val room: String,
        val member: String,
        val now: Long,
        val members: List<String>,
        val state: State?,
        val queue: Queue?,
    ) : HubFrame

    data class Members(
        val members: List<String>,
    ) : HubFrame

    data class Chat(
        val name: String,
        val text: String,
        val at: Long,
    ) : HubFrame

    data class Error(
        val error: String,
    ) : HubFrame
}

/** A frame the phone sends to the hub. */
sealed interface HubClientFrame {
    data class Join(
        val room: String,
        val name: String,
        val member: String? = null,
    ) : HubClientFrame

    data class State(
        val track: TrackInfo,
        val position: Long,
        val playing: Boolean,
    ) : HubClientFrame

    data class Queue(
        val tracks: List<TrackInfo>,
        val index: Int,
    ) : HubClientFrame

    data class Chat(
        val text: String,
    ) : HubClientFrame

    data object Leave : HubClientFrame
}

/**
 * JSON text frames of the Hikari Music hub's Listen Together room. Tracks travel as protocol
 * tracks (`source` + id, duration in seconds); [TrackInfo] keeps the app's song id and milliseconds.
 */
object HubTogetherCodec {
    const val MAX_NAME = 30
    const val MAX_CHAT = 300
    const val MAX_QUEUE = 500
    private const val MAX_TEXT = 500
    private const val MAX_COVER = 2000
    private const val MAX_POSITION = 86_400_000L
    const val ROOM_CODE_LENGTH = 6
    private val ROOM = Regex("[ABCDEFGHJKLMNPQRSTUVWXYZ23456789]{$ROOM_CODE_LENGTH}")
    private val MEMBER = Regex("[0-9a-f]{16}")
    private val VIDEO_ID = Regex("[A-Za-z0-9_-]{11}")
    private val SOUNDCLOUD_ID = Regex("[0-9]{1,20}")
    private val json = Json { ignoreUnknownKeys = false }

    fun isRoomCode(code: String): Boolean = ROOM.matches(code)

    /** Whether a song id can travel to the hub (YouTube or SoundCloud). */
    fun isShareable(songId: String): Boolean = protocolId(songId) != null

    fun encode(frame: HubClientFrame): String {
        val value =
            when (frame) {
                is HubClientFrame.Join -> {
                    require(frame.room.isEmpty() || isRoomCode(frame.room)) { "bad room code" }
                    require(frame.member == null || MEMBER.matches(frame.member)) { "bad member id" }
                    buildJsonObject {
                        put("type", "join")
                        put("room", frame.room)
                        put("name", cleanName(frame.name))
                        frame.member?.let { put("member", it) }
                    }
                }

                is HubClientFrame.State -> {
                    buildJsonObject {
                        put("type", "state")
                        put("track", requireNotNull(track(frame.track)) { "track cannot be shared" })
                        put("position", frame.position.coerceIn(0L, MAX_POSITION))
                        put("playing", frame.playing)
                    }
                }

                is HubClientFrame.Queue -> {
                    require(frame.index >= 0)
                    buildJsonObject {
                        put("type", "queue")
                        put("tracks", buildJsonArray { frame.tracks.take(MAX_QUEUE).forEach { add(requireNotNull(track(it))) } })
                        put("index", frame.index)
                    }
                }

                is HubClientFrame.Chat -> {
                    require(frame.text.isNotEmpty() && frame.text.length <= MAX_CHAT)
                    buildJsonObject {
                        put("type", "chat")
                        put("text", frame.text)
                    }
                }

                HubClientFrame.Leave -> {
                    buildJsonObject { put("type", "leave") }
                }
            }
        return value.toString()
    }

    /** A hub frame, or null for anything that does not match the schema. */
    fun decode(text: String): HubFrame? =
        runCatching {
            val value = json.parseToJsonElement(text) as? JsonObject ?: return null
            when (value.str("type")) {
                "welcome" -> {
                    HubFrame.Welcome(
                        room = value.str("room")?.takeIf(::isRoomCode) ?: return null,
                        member = value.str("member")?.takeIf(MEMBER::matches) ?: return null,
                        now = value.long("now") ?: return null,
                        members = value.names("members") ?: return null,
                        state = value["state"].nullable { hubState(it) ?: return null },
                        queue = value["queue"].nullable { hubQueue(it) ?: return null },
                    )
                }

                "state" -> {
                    hubState(value)
                }

                "queue" -> {
                    hubQueue(value)
                }

                "members" -> {
                    HubFrame.Members(value.names("members") ?: return null)
                }

                "chat" -> {
                    HubFrame.Chat(
                        name = value.str("name")?.takeIf { it.length <= MAX_NAME } ?: return null,
                        text = value.str("text")?.takeIf { it.isNotEmpty() && it.length <= MAX_CHAT } ?: return null,
                        at = value.long("at") ?: return null,
                    )
                }

                "error" -> {
                    HubFrame.Error(value.str("error") ?: return null)
                }

                else -> {
                    null
                }
            }
        }.getOrNull()

    /** A client frame as the hub would accept it, or null (the hub's `decode`, used to check what the phone sends). */
    fun decodeClient(text: String): HubClientFrame? =
        runCatching {
            val value = json.parseToJsonElement(text) as? JsonObject ?: return null
            when (value.str("type")) {
                "join" -> {
                    if (!value.only("type", "room", "name", "member")) return null
                    val room = value.str("room") ?: return null
                    if (room.isNotEmpty() && !isRoomCode(room)) return null
                    val member = value["member"]?.let { (it as? JsonPrimitive)?.takeIf(JsonPrimitive::isString)?.content ?: return null }
                    if (member != null && !MEMBER.matches(member)) return null
                    HubClientFrame.Join(room, value.str("name")?.takeIf { it.length <= MAX_NAME } ?: return null, member)
                }

                "state" -> {
                    if (!value.only("type", "track", "position", "playing")) return null
                    HubClientFrame.State(
                        track = trackInfo(value["track"]) ?: return null,
                        position = value.long("position")?.takeIf { it in 0..MAX_POSITION } ?: return null,
                        playing = (value["playing"] as? JsonPrimitive)?.takeUnless(JsonPrimitive::isString)?.booleanOrNull ?: return null,
                    )
                }

                "queue" -> {
                    if (!value.only("type", "tracks", "index")) return null
                    val tracks = (value["tracks"] as? JsonArray)?.takeIf { it.size <= MAX_QUEUE } ?: return null
                    HubClientFrame.Queue(
                        tracks = tracks.map { trackInfo(it) ?: return null },
                        index = value.long("index")?.takeIf { it >= 0 }?.toInt() ?: return null,
                    )
                }

                "chat" -> {
                    if (!value.only("type", "text")) return null
                    HubClientFrame.Chat(value.str("text")?.takeIf { it.isNotEmpty() && it.length <= MAX_CHAT } ?: return null)
                }

                "leave" -> {
                    if (!value.only("type")) return null
                    HubClientFrame.Leave
                }

                else -> {
                    null
                }
            }
        }.getOrNull()

    /** Display names as the hub makes them: at most 30 chars, no control chars or `<>`, "Guest" when empty. */
    fun cleanName(name: String): String =
        name
            .filterNot { it.isISOControl() || it == '<' || it == '>' }
            .trim()
            .take(MAX_NAME)
            .ifEmpty { "Guest" }

    private fun hubState(value: JsonObject): HubFrame.State? =
        HubFrame.State(
            track = trackInfo(value["track"]) ?: return null,
            position = value.long("position")?.takeIf { it in 0..MAX_POSITION } ?: return null,
            playing = (value["playing"] as? JsonPrimitive)?.booleanOrNull ?: return null,
            at = value.long("at") ?: return null,
            by = value.str("by") ?: return null,
        )

    private fun hubQueue(value: JsonObject): HubFrame.Queue? {
        val tracks = (value["tracks"] as? JsonArray)?.takeIf { it.size <= MAX_QUEUE } ?: return null
        return HubFrame.Queue(
            tracks = tracks.map { trackInfo(it) ?: return null },
            index = value.long("index")?.takeIf { it >= 0 }?.toInt() ?: return null,
            by = value.str("by") ?: return null,
        )
    }

    private fun track(info: TrackInfo): JsonObject? {
        val (source, id) = protocolId(info.id) ?: return null
        return buildJsonObject {
            put("source", source)
            put("id", id)
            put("title", info.title.take(MAX_TEXT))
            put("artist", info.artist.take(MAX_TEXT))
            info.album?.takeIf(String::isNotBlank)?.let { put("album", it.take(MAX_TEXT)) }
            put("duration", (info.duration / 1000).coerceAtLeast(0))
            info.thumbnail?.takeIf { it.length <= MAX_COVER }?.let { put("cover", it) }
        }
    }

    private fun trackInfo(element: JsonElement?): TrackInfo? {
        val value = element as? JsonObject ?: return null
        if (!value.only("source", "id", "title", "artist", "album", "duration", "cover")) return null
        val id = value.str("id") ?: return null
        val songId =
            when (value.str("source")) {
                "yt" -> id.takeIf(VIDEO_ID::matches)
                "sc" -> id.takeIf(SOUNDCLOUD_ID::matches)?.let { SOUNDCLOUD_ID_PREFIX + it }
                else -> null
            } ?: return null
        return TrackInfo(
            id = songId,
            title = value.str("title")?.takeIf { it.length <= MAX_TEXT } ?: return null,
            artist = value.str("artist")?.takeIf { it.length <= MAX_TEXT } ?: return null,
            album = value["album"]?.let { value.str("album")?.takeIf { it.length <= MAX_TEXT } ?: return null },
            duration = (value.long("duration")?.takeIf { it >= 0 } ?: return null) * 1000,
            thumbnail = value["cover"]?.let { value.str("cover")?.takeIf { it.length <= MAX_COVER } ?: return null },
        )
    }

    private fun protocolId(songId: String): Pair<String, String>? =
        when {
            VIDEO_ID.matches(songId) -> "yt" to songId
            songId.startsWith(SOUNDCLOUD_ID_PREFIX) -> songId.removePrefix(SOUNDCLOUD_ID_PREFIX).takeIf(SOUNDCLOUD_ID::matches)?.let { "sc" to it }
            else -> null
        }

    private fun JsonObject.only(vararg keys: String): Boolean = this.keys.all { it in keys }

    private fun JsonObject.str(key: String): String? = (this[key] as? JsonPrimitive)?.takeIf(JsonPrimitive::isString)?.contentOrNull

    private fun JsonObject.long(key: String): Long? = (this[key] as? JsonPrimitive)?.takeUnless(JsonPrimitive::isString)?.longOrNull

    private fun JsonObject.names(key: String): List<String>? =
        (this[key] as? JsonArray)?.map { (it as? JsonPrimitive)?.takeIf(JsonPrimitive::isString)?.content ?: return null }

    private inline fun <T> JsonElement?.nullable(read: (JsonObject) -> T): T? =
        when (this) {
            null, JsonNull -> null
            is JsonObject -> read(this)
            else -> throw IllegalArgumentException("not an object")
        }
}
