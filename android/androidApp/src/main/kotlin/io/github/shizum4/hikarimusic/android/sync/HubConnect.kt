package io.github.shizum4.hikarimusic.android.sync

import android.content.Context
import android.os.Build
import android.os.SystemClock
import androidx.core.content.edit
import io.github.shizum4.hikarimusic.android.BuildConfig
import io.github.shizum4.hikarimusic.shared.deviceconnect.DcLocalPlaybackState
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.playback.MusicQueueSnapshot
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.put
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import timber.log.Timber
import java.util.UUID
import java.util.concurrent.TimeUnit

/** One Hikari Music hub session for the linked profile, owned by the playback service. */
internal class HubConnect(context: Context, private val sync: HubSync) {
    private val preferences = context.getSharedPreferences("hikari-connect", Context.MODE_PRIVATE)
    private val id = preferences.getString("id", null) ?: UUID.randomUUID().toString().also {
        preferences.edit { putString("id", it) }
    }
    private val http = OkHttpClient.Builder().pingInterval(20, TimeUnit.SECONDS).build()
    private var socket: WebSocket? = null
    private var moveLocal: ((String) -> Unit)? = null
    private var requestReconnect: (() -> Unit)? = null
    private val mutableState = MutableStateFlow(ViewState())
    val state = mutableState.asStateFlow()

    data class Device(val id: String, val name: String, val canPlay: Boolean)

    data class ViewState(
        val online: Boolean = false,
        val separate: Boolean = false,
        val hasLocalTrack: Boolean = false,
        val devices: List<Device> = emptyList(),
        val active: String? = null,
        val track: SongItem? = null,
        val position: Long = 0,
        val receivedAt: Long = 0,
        val playing: Boolean = false,
        val volume: Int = 100,
        val queue: List<SongItem> = emptyList(),
        val index: Int = 0,
        val error: String? = null,
    )

    fun isHere(device: String) = id == device

    fun remoteTarget(): String? = state.value.let { current ->
        current.active?.takeIf { current.online && !current.separate && !isHere(it) }
    }

    fun transfer(to: String) {
        if (state.value.separate) {
            moveLocal?.invoke(to)
        } else {
            send("transfer") { put("to", to) }
        }
    }

    fun toggleSeparate() {
        if (!state.value.online) return
        if (state.value.separate) requestReconnect?.invoke()
        else send("mode") { put("separate", true); put("group", true) }
    }

    private fun updateMode(separate: Boolean) {
        mutableState.value = state.value.copy(separate = separate, error = null)
    }

    fun queueOnRemote(songs: List<SongItem>, next: Boolean): Boolean {
        val to = remoteTarget() ?: return false
        val tracks = songs.asSequence().filterNot(SongItem::isUnavailable).mapNotNull(HubSync::track).take(500).toList()
        if (tracks.isEmpty()) return false
        send("command") {
            put("to", to)
            put("action", if (next) "playnext" else "add")
            put("tracks", JsonArray(tracks))
        }
        return true
    }

    fun playOnRemote(songs: List<SongItem>, index: Int): Boolean {
        val to = remoteTarget() ?: return false
        val selected = songs.getOrNull(index)?.takeUnless(SongItem::isUnavailable)?.let(HubSync::track) ?: return false
        val shareable = songs.withIndex().mapNotNull { (at, song) ->
            song.takeUnless(SongItem::isUnavailable)?.let(HubSync::track)?.let { at to it }
        }
        val cursor = shareable.indexOfFirst { it.first == index }
        val start = (cursor - 100).coerceAtLeast(0)
        send("command") {
            put("to", to)
            put("action", "track")
            put("track", selected)
            put("tracks", JsonArray(shareable.drop(start).take(500).map { it.second }))
            put("index", cursor - start)
        }
        return true
    }

    fun command(action: String, value: Long? = null) {
        val to = remoteTarget() ?: return
        send("command") {
            put("to", to)
            put("action", action)
            if (value != null) {
                val field = if (action == "seek") "position" else action
                put(field, value)
            }
        }
    }

    suspend fun run(
        snapshot: suspend () -> DcLocalPlaybackState,
        canPlay: () -> Boolean,
        discard: () -> Unit,
        apply: (JsonObject, List<Int>) -> Unit,
        play: (List<SongItem>, Int, Long, String?) -> Unit,
    ) {
        while (true) {
            val target = sync.connectTarget()
            if (target != null) {
                try {
                    session(target, snapshot, canPlay, discard, apply, play)
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (failure: Exception) {
                    Timber.w(failure, "Hikari Connect disconnected")
                }
            }
            delay(2_000)
        }
    }

    private suspend fun session(
        target: Pair<String, String>,
        snapshot: suspend () -> DcLocalPlaybackState,
        canPlay: () -> Boolean,
        discard: () -> Unit,
        apply: (JsonObject, List<Int>) -> Unit,
        play: (List<SongItem>, Int, Long, String?) -> Unit,
    ) = coroutineScope {
        val (address, profile) = target
        val messages = Channel<JsonObject>(64)
        val kind = if (Build.MANUFACTURER.equals("Oculus", true) || Build.MANUFACTURER.equals("Meta", true)) "quest" else "phone"
        val hello = buildJsonObject {
            put("type", "hello")
            put("profile", profile)
            put("device", buildJsonObject {
                put("id", id)
                put("kind", kind)
                put("name", Build.MODEL.trim().take(30).ifBlank { "Android" })
                put("version", BuildConfig.VERSION_NAME)
                put("canPlay", canPlay())
            })
        }
        val request = Request.Builder().url(address.trimEnd('/') + "/api/connect").build()
        val linked = http.newWebSocket(request, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                webSocket.send(hello.toString())
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                val frame = runCatching { Json.parseToJsonElement(text).jsonObject }.getOrNull() ?: return
                if (messages.trySend(frame).isFailure) webSocket.cancel()
            }

            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                webSocket.close(code, null)
                messages.close()
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                messages.close(t)
            }
        })
        socket = linked
        var indices = emptyList<Int>()
        var queueVersion: MusicQueueSnapshot? = null
        var lastPosition = 0L
        var lastPublishedAt = 0L
        var lastState: JsonObject? = null
        var queueDevice: String? = null

        fun stateFrame(frame: JsonObject) {
            val sender = frame.string("from")
            if (sender == id) return
            mutableState.value = state.value.copy(
                track = frame.objectAt("track")?.let(HubSync::songItem),
                position = frame.number("position"),
                receivedAt = SystemClock.elapsedRealtime(),
                playing = frame.string("playing") == "true",
                volume = frame.number("volume").toInt(),
                queue = state.value.queue.takeIf { sender == queueDevice }.orEmpty(),
                index = state.value.index.takeIf { sender == queueDevice } ?: 0,
            )
        }

        fun queueFrame(frame: JsonObject) {
            queueDevice = frame.string("from")
            if (queueDevice != id) {
                mutableState.value = state.value.copy(queue = frame.songs(), index = frame.number("index").toInt())
            }
        }

        fun publishLocal(local: DcLocalPlaybackState, force: Boolean = false): Boolean {
            val current = local.queue.currentIndex
            val track = local.queue.displayedItems.getOrNull(current)?.let(HubSync::track)
            val now = SystemClock.elapsedRealtime()
            if (track == null || !(force || state.value.separate || local.ready && (local.playing || state.value.active == id))) {
                if (!state.value.separate && state.value.active == id && !local.playing && lastState?.string("playing") == "true") {
                    val previous = checkNotNull(lastState)
                    val paused = JsonObject(previous + ("playing" to JsonPrimitive(false)))
                    send("state") {
                        paused.forEach { (key, value) -> put(key, value) }
                        put("position", lastPosition.coerceIn(0, 86_400_000))
                    }
                    lastState = paused
                }
                return false
            }
            if (force || local.queue != queueVersion) {
                val shareable = local.queue.displayedItems.withIndex().mapNotNull { (index, song) ->
                    HubSync.track(song)?.let { index to it }
                }
                val cursor = shareable.indexOfFirst { it.first == current }
                val start = (cursor - 100).coerceAtLeast(0)
                val shared = shareable.drop(start).take(500)
                indices = shared.map { it.first }
                send("queue") {
                    put("tracks", JsonArray(shared.map { it.second }))
                    put("index", cursor - start)
                }
                queueVersion = local.queue
            }
            val wireState = buildJsonObject {
                put("track", track)
                put("playing", local.playing)
                put("volume", (local.volume * 100).toInt().coerceIn(0, 100))
                put("repeat", local.repeatMode.name.lowercase())
                put("shuffle", local.queue.isShuffled)
            }
            val moved = kotlin.math.abs(local.positionMs - lastPosition) > 1_500
            if (force || wireState != lastState || moved || now - lastPublishedAt >= 5_000) {
                send("state") {
                    wireState.forEach { (key, value) -> put(key, value) }
                    put("position", local.positionMs.coerceIn(0, 86_400_000))
                }
                lastState = wireState
                lastPublishedAt = now
            }
            lastPosition = local.positionMs
            return true
        }

        requestReconnect = {
            launch {
                publishLocal(snapshot(), force = true)
                send("mode") { put("separate", false); put("group", true) }
            }
        }
        moveLocal = { to ->
            launch {
                if (state.value.separate) {
                    publishLocal(snapshot(), force = true)
                    send("transfer") {
                        put("to", to)
                        put("local", true)
                    }
                }
            }
        }

        val publisher = launch {
            var lastTargetCheck = 0L
            while (true) {
                val now = SystemClock.elapsedRealtime()
                if (now - lastTargetCheck >= 2_000) {
                    if (sync.connectTarget() != target) {
                        messages.close()
                        break
                    }
                    lastTargetCheck = now
                }
                if (state.value.online && canPlay()) {
                    val local = snapshot()
                    val hasLocalTrack = local.queue.displayedItems.getOrNull(local.queue.currentIndex)?.let(HubSync::track) != null
                    mutableState.value = state.value.copy(hasLocalTrack = hasLocalTrack)
                    publishLocal(local)
                }
                delay(400)
            }
        }
        try {
            for (frame in messages) {
                when (frame.string("type")) {
                    "welcome", "devices" -> {
                        val devices = frame["devices"]?.jsonArray.orEmpty().map { entry ->
                            val item = entry.jsonObject
                            Device(item.string("id").orEmpty(), item.string("name").orEmpty(), item.string("canPlay") == "true")
                        }
                        val active = frame.string("active")
                        if (active == id && active != state.value.active) lastState = null
                        mutableState.value = state.value.copy(online = true, devices = devices, active = active)
                        frame.objectAt("queue")?.let(::queueFrame)
                        frame.objectAt("state")?.let(::stateFrame)
                    }
                    "state" -> stateFrame(frame)
                    "queue" -> queueFrame(frame)
                    "command" -> if (!state.value.separate) apply(frame, indices)
                    "mode" -> {
                        updateMode(frame.string("separate") == "true")
                        queueVersion = null
                        lastState = null
                        if (state.value.separate) publishLocal(snapshot(), force = true)
                    }
                    "joined" -> {
                        discard()
                        updateMode(false)
                        queueVersion = null
                        lastState = null
                    }
                    "play" -> {
                        val incoming = frame.objectAt("state") ?: continue
                        val song = incoming.objectAt("track")?.let(HubSync::songItem) ?: continue
                        queueVersion = null
                        lastState = null
                        val remoteQueue = frame.objectAt("queue")
                        val songs = remoteQueue?.songs().orEmpty()
                        val index = remoteQueue?.number("index")?.toInt() ?: 0
                        val matching = if (songs.getOrNull(index)?.id == song.id) index else songs.indexOfFirst { it.id == song.id }
                        play(
                            if (matching < 0) listOf(song) else songs,
                            matching.coerceAtLeast(0),
                            incoming.number("position"),
                            incoming.string("repeat"),
                        )
                    }
                    "error" -> mutableState.value = state.value.copy(error = frame.string("error"))
                }
            }
        } finally {
            publisher.cancel()
            socket = null
            moveLocal = null
            requestReconnect = null
            mutableState.value = ViewState()
            linked.cancel()
        }
    }

    private fun send(type: String, fields: JsonObjectBuilder.() -> Unit) {
        socket?.send(buildJsonObject {
            put("type", type)
            fields()
        }.toString())
    }

    private fun JsonObject.songs() = get("tracks")?.jsonArray.orEmpty().map { HubSync.songItem(it.jsonObject) }
    private fun JsonObject.objectAt(key: String) = get(key) as? JsonObject
}

internal fun JsonObject.string(key: String) = (get(key) as? JsonPrimitive)?.contentOrNull
internal fun JsonObject.number(key: String) = string(key)?.toLongOrNull() ?: 0L
