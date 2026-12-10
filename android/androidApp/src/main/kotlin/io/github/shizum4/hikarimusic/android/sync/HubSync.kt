/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.android.sync

import android.content.Context
import io.github.shizum4.hikarimusic.android.profiles.HikariLibrary
import io.github.shizum4.hikarimusic.android.sync.SyncMerge.at
import io.github.shizum4.hikarimusic.android.sync.SyncMerge.isTombstone
import io.github.shizum4.hikarimusic.shared.db.MusicDatabase
import io.github.shizum4.hikarimusic.shared.db.entities.Event
import io.github.shizum4.hikarimusic.shared.db.entities.HikariMeta
import io.github.shizum4.hikarimusic.shared.db.entities.PlaylistEntity
import io.github.shizum4.hikarimusic.shared.db.entities.PlaylistSongMap
import io.github.shizum4.hikarimusic.shared.db.entities.toSongItem
import io.github.shizum4.hikarimusic.shared.db.upsertHistorySong
import io.github.shizum4.hikarimusic.shared.model.AlbumTiny
import io.github.shizum4.hikarimusic.shared.model.ArtistTiny
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.profiles.Profiles
import io.github.shizum4.hikarimusic.shared.settings.Settings
import io.github.shizum4.hikarimusic.shared.settings.YouTubeAccountMode
import io.github.shizum4.hikarimusic.shared.soundcloud.soundCloudSongId
import io.github.shizum4.hikarimusic.shared.state.SongLikeState
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.merge
import io.github.shizum4.hikarimusic.shared.db.withDatabaseTransaction
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.datetime.Instant
import kotlinx.datetime.TimeZone
import kotlinx.datetime.toInstant
import kotlinx.datetime.toLocalDateTime
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import timber.log.Timber
import java.io.File
import java.util.UUID
import java.util.concurrent.TimeUnit

/**
 * Keeps the current profile's library in step with the PC hub (`hikari-music --hub`, docs/SYNC.md).
 *
 * The phone keeps a shadow: the merged document of the last sync. It builds its own document by
 * laying what it models (song likes, downloads, history, the unlike setting, the profile name) over
 * the shadow, so entries it does not model (liked albums and artists, playlists) pass through, and
 * an entry keeps its `at` until it really changes here. The hub's answer is merged in and applied
 * through the same paths the UI uses, so likes and playlists stay metadata: a merge never
 * downloads or deletes files on this device.
 */
class HubSync(
    context: Context,
    private val database: MusicDatabase,
    private val library: HikariLibrary,
    private val spotifyFullAccount: () -> Boolean,
) {
    data class HubProfile(
        val id: String,
        val name: String,
    )

    private val shadows = File(context.filesDir, "hub-sync")
    private val dao get() = database.dao()
    private val mutex = Mutex()
    private val json = Json { ignoreUnknownKeys = true }
    private val http =
        OkHttpClient
            .Builder()
            .connectTimeout(5, TimeUnit.SECONDS)
            .readTimeout(20, TimeUnit.SECONDS)
            .build()
    private val _status = MutableStateFlow<String?>(null)

    /** null while not connected, "" after a sync that worked, else why the last one failed. */
    val status = _status.asStateFlow()

    private val _lastSynced = MutableStateFlow<Long?>(null)

    /** When the last sync that worked finished, in epoch ms; null before one has this run. */
    val lastSynced = _lastSynced.asStateFlow()

    private val _syncing = MutableStateFlow(false)

    /** True while a sync is talking to the PC, so Settings can show it working. */
    val syncing = _syncing.asStateFlow()

    val pausedForYouTube: Boolean
        get() = Settings.shared.youTubeAccountMode == YouTubeAccountMode.FULL && Settings.shared.hasYouTubeAccount

    val pausedForSpotify: Boolean get() = spotifyFullAccount()

    private val paused: Boolean get() = pausedForYouTube || pausedForSpotify

    suspend fun address(): String? = dao.meta(HUB_KEY)

    /** Asks a PC for its profiles; throws with a readable message when it is not a Hikari Music PC. */
    suspend fun probe(address: String): List<HubProfile> =
        withContext(Dispatchers.IO) {
            val base = normalized(address)
            val health = get("$base/api/health")
            check(health["app"]?.jsonPrimitive?.contentOrNull == "hikari-music") { "Not a Hikari Music PC" }
            get("$base/api/profiles").getValue("profiles").jsonArray.map {
                val profile = it.jsonObject
                HubProfile(profile.getValue("id").jsonPrimitive.content, profile.getValue("name").jsonPrimitive.content)
            }
        }

    /** Links the current profile to [hubProfile] on the PC at [address], or adds it there as new when null. */
    suspend fun connect(
        address: String,
        hubProfile: String?,
    ) {
        val profile = currentProfile() ?: return
        val base = normalized(address)
        // Linking takes the PC profile's identity: its name replaces this one, so it is not renamed on the PC.
        val hubIdentity =
            hubProfile?.let { id ->
                withContext(Dispatchers.IO) { get("$base/api/profiles/$id") }.obj("doc").obj("profile")
            }
        mutex.withLock {
            dao.upsertMeta(HikariMeta(HUB_KEY, base))
            // Android profile ids are UUIDs already, so "add as new" keeps the phone's id.
            dao.upsertMeta(HikariMeta(LINK_KEY + profile, hubProfile ?: profile))
            dao.deleteMeta(REV_KEY + profile)
            shadowFile(profile).delete()
            if (hubProfile != null && hubIdentity != null) {
                writeShadow(profile, JsonObject(emptyDoc(hubProfile) + ("profile" to hubIdentity)))
                val name = hubIdentity.str("name")
                Profiles.all().firstOrNull { it.id == profile }?.let { local ->
                    if (name != null && name != local.name) Profiles.update(local.copy(name = name))
                }
            }
        }
        syncOnce()
    }

    suspend fun disconnect() =
        mutex.withLock {
            dao.deleteMeta(HUB_KEY)
            _status.value = null
            _lastSynced.value = null
        }

    /** Push local edits after they settle and poll for changes from the PC while foregrounded. */
    @OptIn(FlowPreview::class)
    suspend fun run(): Unit = coroutineScope {
        launch {
            merge(
                SongLikeState.likedSongsFlow.drop(1).map { Unit },
                library.settledProfile.drop(1).map { Unit },
                database.invalidationTracker.createFlow(
                    "playlist", "playlist_song_map", "event", "hikari_download",
                    emitInitialState = false,
                ).map { Unit },
            ).debounce(600).collect { syncOnce() }
        }
        while (true) {
            syncOnce()
            delay(POLL_MS)
        }
    }

    internal data class NearbySettings(val code: String, val addresses: String, val profile: String? = null)

    internal fun nearbySettings() =
        merge(
            library.settledProfile.map { Unit },
            database.invalidationTracker.createFlow("hikari_meta").map { Unit },
        ).map {
            val profile = currentProfile()
            if (profile == null || address() != null) NearbySettings("", "")
            else NearbySettings(dao.meta(NEARBY_KEY + profile).orEmpty(), dao.meta(NEARBY_ADDRESSES_KEY + profile).orEmpty(), profile)
        }.distinctUntilChanged()

    internal fun createNearbyCode(): String = NearbyLibraryTransport.createCode()

    internal suspend fun setNearbySettings(code: String, addresses: String): Boolean = mutex.withLock {
        val value = code.trim()
        if (value.isNotEmpty() && NearbyLibraryTransport.decodeCode(value) == null) return@withLock false
        val profile = currentProfile() ?: return@withLock false
        database.withDatabaseTransaction {
            dao.upsertMeta(HikariMeta(NEARBY_KEY + profile, value))
            dao.upsertMeta(HikariMeta(NEARBY_ADDRESSES_KEY + profile, addresses.trim()))
        }
        true
    }

    internal suspend fun runNearby() {
        nearbySettings().collectLatest { settings ->
            val key = NearbyLibraryTransport.decodeCode(settings.code) ?: return@collectLatest
            val profile = settings.profile ?: return@collectLatest
            NearbyLibraryTransport.run(
                key,
                settings.addresses,
                snapshot = { nearbyDocument(profile, settings.code) },
                merge = { mergeNearby(profile, settings.code, it) },
            )
        }
    }

    private suspend fun validNearby(profile: String, code: String): Boolean =
        !paused && currentProfile() == profile && address() == null && dao.meta(NEARBY_KEY + profile) == code

    private suspend fun nearbyDocument(profile: String, code: String): JsonObject? = mutex.withLock {
        if (!validNearby(profile, code)) return@withLock null
        val id = dao.meta(LINK_KEY + profile) ?: profile
        val shadow = readShadow(profile) ?: emptyDoc(id)
        val local = build(profile, id, shadow)
        if (!validNearby(profile, code)) return@withLock null
        if (local != shadow) writeShadow(profile, local)
        local
    }

    private suspend fun mergeNearby(profile: String, code: String, incoming: JsonObject): JsonObject? = mutex.withLock {
        if (!validNearby(profile, code) || (incoming["v"] as? JsonPrimitive)?.longOrNull != 1L) return@withLock null
        val id = dao.meta(LINK_KEY + profile) ?: profile
        val shadow = readShadow(profile) ?: emptyDoc(id)
        val local = build(profile, id, shadow)
        val merged = SyncMerge.merge(local, JsonObject(incoming + ("profile" to local.obj("profile"))))
        if (!validNearby(profile, code)) return@withLock null
        if (merged != local) {
            apply(profile, local, merged)
            SongLikeState.awaitPersistence()
        }
        if (merged != shadow) writeShadow(profile, merged)
        _lastSynced.value = System.currentTimeMillis()
        merged
    }

    internal fun connectTargets() =
        merge(
            library.settledProfile.map { Unit },
            database.invalidationTracker.createFlow("hikari_meta").map { Unit },
        ).map { connectTarget() }.distinctUntilChanged()

    internal suspend fun connectTarget(): Pair<String, String>? = mutex.withLock {
        val profile = currentProfile() ?: return@withLock null
        val hub = address() ?: return@withLock null
        val id = dao.meta(LINK_KEY + profile) ?: return@withLock null
        hub to id
    }

    suspend fun syncOnce() =
        withContext(Dispatchers.IO) {
            mutex.withLock {
                if (paused) return@withLock
                val hub = address() ?: return@withLock
                library.awaitInitialProfile()
                val profile = currentProfile() ?: return@withLock
                val id = dao.meta(LINK_KEY + profile) ?: return@withLock
                _syncing.value = true
                try {
                    if (sync(hub, profile, id)) {
                        _status.value = ""
                        _lastSynced.value = System.currentTimeMillis()
                    }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Timber.tag(TAG).w(e, "hub sync failed")
                    _status.value = e.message ?: e.javaClass.simpleName
                } finally {
                    _syncing.value = false
                }
            }
        }

    private suspend fun sync(
        hub: String,
        profile: String,
        id: String,
    ): Boolean {
        val stored = readShadow(profile)
        val shadow = stored ?: emptyDoc(id)
        if (dao.meta(SOUNDCLOUD_REPLAY_KEY + profile) == null) {
            // Before SoundCloud, sc: entries in the shadow were passed through, never applied: apply them
            // once, or the first build would read them as unliked or removed here.
            if (stored != null) apply(profile, withoutSoundCloud(stored), stored)
            dao.upsertMeta(HikariMeta(SOUNDCLOUD_REPLAY_KEY + profile, "1"))
        }
        val local = build(profile, id, shadow)
        val lastRev = dao.meta(REV_KEY + profile)
        if (local == shadow && lastRev != null) {
            val hubRev =
                get("$hub/api/profiles").getValue("profiles").jsonArray
                    .map { it.jsonObject }
                    .firstOrNull { it["id"]?.jsonPrimitive?.content == id }
                    ?.get("rev")
                    ?.jsonPrimitive
                    ?.content
            if (hubRev == lastRev) return !paused && currentProfile() == profile
        }
        // Only send changed like registers. Replaying the shadow can undo a date repair on the hub.
        val entries = local.obj("likes").obj("songs")
        val before = shadow.obj("likes").obj("songs")
        val changes = entries.filter { (key, entry) -> before[key] != entry }
        val outgoing = JsonObject(local + ("likes" to JsonObject(local.obj("likes") + ("songs" to JsonObject(changes)))))
        if (paused || currentProfile() != profile) return false
        val answer = post("$hub/api/profiles/$id/merge", outgoing)
        val merged = answer.getValue("doc").jsonObject
        // The user may have switched profile while the request ran; the next sync covers it.
        if (paused || currentProfile() != profile) return false
        apply(profile, local, merged)
        SongLikeState.awaitPersistence()
        writeShadow(profile, merged)
        dao.upsertMeta(HikariMeta(REV_KEY + profile, answer.getValue("rev").jsonPrimitive.content))
        return true
    }

    // Building the phone's document

    private suspend fun build(
        profile: String,
        id: String,
        shadow: JsonObject,
    ): JsonObject {
        val likedSongs = SongLikeState.likedSongsFlow.value
        val now = System.currentTimeMillis()
        val name =
            Profiles.all().firstOrNull { it.id == profile }?.name?.trim()?.take(40)?.ifBlank { null } ?: "Me"
        val shadowProfile = shadow.obj("profile")
        val profileEntry =
            if (shadowProfile.str("name") == name) {
                shadowProfile
            } else {
                buildJsonObject {
                    put("id", id)
                    put("name", name)
                    put("photo", shadowProfile.str("photo") ?: "")
                    put("at", now)
                }
            }

        // Song likes: an entry changes only when its state here differs from the shadow.
        val shadowSongs = shadow.obj("likes").obj("songs")
        val songs = LinkedHashMap<String, JsonElement>(shadowSongs)
        val likedKeys = HashSet<String>()
        var likedDates: Map<String, Long>? = null
        for (song in likedSongs) {
            val key = key(song.id) ?: continue
            likedKeys += key
            val track = track(song) ?: continue
            val previous = shadowSongs[key]?.jsonObject
            if (previous?.isTombstone() == false) continue
            if (likedDates == null && song.libraryAddedAt == null) {
                likedDates =
                    dao.songMarks().mapNotNull { mark ->
                        mark.likedDate?.toInstant(TimeZone.UTC)?.toEpochMilliseconds()?.let { mark.id to it }
                    }.toMap()
            }
            val at = (song.libraryAddedAt ?: likedDates?.get(song.id))?.takeIf { it in 1..now } ?: 0L
            // A cached like with no evidence of a new action cannot revive a newer removal.
            if (previous == null || at > previous.at()) songs[key] = live(at, track)
        }
        // Only keys the phone models can be unliked here; anything else passes through.
        for ((key, entry) in shadowSongs) {
            if (songId(key) != null && key !in likedKeys && !entry.jsonObject.isTombstone()) songs[key] = tombstone(now)
        }

        // Downloads: the hold table keeps its own `at`, newer than the shadow means changed here.
        val shadowDownloads = shadow.obj("downloads")
        val downloads = LinkedHashMap<String, JsonElement>(shadowDownloads)
        for (row in dao.hikariDownloadsOf(profile)) {
            val key = key(row.songId) ?: continue
            val before = shadowDownloads[key]?.jsonObject
            if (before != null && row.at <= before.at()) continue
            if (row.deleted) {
                if (before == null || !before.isTombstone()) downloads[key] = tombstone(row.at)
            } else if (before == null || before.isTombstone()) {
                val track = dao.getSongById(row.songId)?.toSongItem()?.let(::track) ?: continue
                downloads[key] = live(row.at, track)
            }
        }

        // History: the shadow plus plays made here since.
        val history = shadow.array("history").map { it.jsonObject }.toMutableList()
        val known = history.mapTo(HashSet()) { it.str("id") }
        val install = installId()
        for (event in dao.recentEvents(RECENT_EVENTS)) {
            val token = event.remoteFeedbackToken
            val eventId = if (token != null && token.startsWith(HUB_EVENT)) token.removePrefix(HUB_EVENT) else "$install-${event.id}"
            if (eventId in known) continue
            val track = dao.getSongById(event.songId)?.toSongItem()?.let(::track) ?: continue
            history +=
                buildJsonObject {
                    put("id", eventId)
                    put("at", event.timestamp.toInstant(TimeZone.UTC).toEpochMilliseconds())
                    put("track", track)
                }
        }
        history.sortWith(compareByDescending<JsonObject> { it.at() }.thenByDescending { it.str("id") })

        // Own playlists: one register each; unchanged name and song keys keep the shadow's entry.
        val shadowPlaylists = shadow.obj("playlists")
        val playlists = LinkedHashMap<String, JsonElement>(shadowPlaylists)
        val localPlaylists = HashSet<String>()
        for (playlist in dao.ownedPlaylists()) {
            if (!playlist.isLocal || !PLAYLIST_ID.matches(playlist.id)) continue
            val name = playlist.name.trim().take(200).ifBlank { null } ?: continue
            localPlaylists += playlist.id
            val songIds = dao.playlistMapsOf(listOf(playlist.id)).sortedBy { it.position }.map { it.songId }
                .filter(::syncable)
            val before = shadowPlaylists[playlist.id]?.jsonObject?.takeUnless { it.isTombstone() }
            // Compare membership before reading full song rows on each poll.
            val modelled = before?.keys()?.mapNotNull(::songId)
            if (before != null && before.str("name") == name && modelled == songIds) continue
            val byId = dao.getSongsByIds(songIds).associateBy { it.song.id }
            val items = songIds.mapNotNull { id -> byId[id]?.toSongItem()?.let(::track) }
            playlists[playlist.id] =
                buildJsonObject {
                    put("at", now)
                    put("name", name)
                    put("items", JsonArray(items))
                    put("keepInSync", (before?.get("keepInSync") as? JsonPrimitive)?.booleanOrNull ?: false)
                    before?.str("sourceId")?.let { put("sourceId", it) }
                }
        }
        for ((id, entry) in shadowPlaylists) {
            if (id !in localPlaylists && !entry.jsonObject.isTombstone()) playlists[id] = tombstone(now)
        }

        val settings = LinkedHashMap<String, JsonElement>(shadow.obj("settings"))
        val unlike = Settings.shared.hikariUnlikeAction
        if (shadow.obj("settings")[UNLIKE_ACTION]?.jsonObject?.str("value") != unlike) {
            settings[UNLIKE_ACTION] =
                buildJsonObject {
                    put("at", now)
                    put("value", unlike)
                }
        }

        return JsonObject(
            linkedMapOf(
                "v" to JsonPrimitive(1),
                "profile" to profileEntry,
                "likes" to JsonObject(shadow.obj("likes") + ("songs" to JsonObject(songs))),
                "playlists" to JsonObject(playlists),
                "history" to JsonArray(history.take(HISTORY_LIMIT)),
                "downloads" to JsonObject(downloads),
                "settings" to JsonObject(settings),
            ),
        )
    }

    // Applying what other devices changed

    private suspend fun apply(
        profile: String,
        local: JsonObject,
        merged: JsonObject,
    ) {
        val sentSongs = local.obj("likes").obj("songs")
        val add = mutableListOf<SongItem>()
        val remove = mutableListOf<String>()
        for ((key, entry) in merged.obj("likes").obj("songs")) {
            if (entry == sentSongs[key]) continue
            val id = songId(key) ?: continue
            val value = entry.jsonObject
            if (value.isTombstone()) remove += id else add += songItem(value.obj("item")).copy(libraryAddedAt = value.at())
        }
        if (add.isNotEmpty()) SongLikeState.addLikes(add, download = false, fromHub = true)
        if (remove.isNotEmpty()) SongLikeState.removeLikes(remove, release = false, fromHub = true)

        val sentPlaylists = local.obj("playlists")
        for ((id, entry) in merged.obj("playlists")) {
            if (entry == sentPlaylists[id] || !PLAYLIST_ID.matches(id)) continue
            val value = entry.jsonObject
            val existing = dao.findPlaylistEntity(id)
            if (value.isTombstone()) {
                if (existing?.isLocal == true) dao.deletePlaylistById(id)
                continue
            }
            val name = value.str("name") ?: continue
            val songs = value.array("items").map { songItem(it.jsonObject) }.filter { syncable(it.id) }
            database.withDatabaseTransaction {
                when {
                    existing == null -> dao.insert(PlaylistEntity(id = id, name = name, isLocal = true))
                    existing.name != name -> dao.update(existing.copy(name = name))
                }
                dao.clearPlaylist(id)
                songs.forEachIndexed { position, song ->
                    dao.upsertHistorySong(song)
                    dao.insert(PlaylistSongMap(playlistId = id, songId = song.id, position = position))
                }
            }
        }

        val sentEvents = local.array("history").mapTo(HashSet()) { it.jsonObject.str("id") }
        for (event in merged.array("history").map { it.jsonObject }) {
            val eventId = event.str("id") ?: continue
            if (eventId in sentEvents) continue
            val song = songItem(event.obj("track"))
            if (!syncable(song.id)) continue
            dao.upsertHistorySong(song)
            dao.insert(
                Event(
                    songId = song.id,
                    timestamp = Instant.fromEpochMilliseconds(event.at()).toLocalDateTime(TimeZone.UTC),
                    playTime = 0,
                    playTimeKnown = false,
                    source = "HUB",
                    remoteFeedbackToken = HUB_EVENT + eventId,
                ),
            )
        }

        merged.obj("settings")[UNLIKE_ACTION]?.jsonObject?.str("value")?.let { value ->
            if (value != Settings.shared.hikariUnlikeAction && value in setOf(HikariLibrary.UNLIKE_DELETE, HikariLibrary.UNLIKE_KEEP)) {
                Settings.shared.hikariUnlikeAction = value
            }
        }

        val name = merged.obj("profile").str("name")
        val current = Profiles.all().firstOrNull { it.id == profile }
        if (name != null && current != null && name != current.name && merged.obj("profile") != local.obj("profile")) {
            Profiles.update(current.copy(name = name))
        }
    }

    // Helpers

    private fun currentProfile(): String? = library.settledProfile.value.takeIf { it.isNotBlank() && it == Settings.shared.currentProfileId }

    private suspend fun installId(): String =
        dao.meta(INSTALL_KEY) ?: UUID.randomUUID().toString().replace("-", "").take(16).also {
            dao.upsertMeta(HikariMeta(INSTALL_KEY, it))
        }

    private fun shadowFile(profile: String) = File(shadows, "$profile.json")

    private fun readShadow(profile: String): JsonObject? =
        runCatching { json.parseToJsonElement(shadowFile(profile).readText()).jsonObject }.getOrNull()

    private fun writeShadow(
        profile: String,
        doc: JsonObject,
    ) {
        shadows.mkdirs()
        val temp = File(shadows, "$profile.json.tmp")
        temp.writeText(doc.toString())
        check(temp.renameTo(shadowFile(profile))) { "Could not save the library sync shadow" }
    }

    private fun get(url: String): JsonObject = call(Request.Builder().url(url).get().build())

    private fun post(
        url: String,
        body: JsonObject,
    ): JsonObject = call(Request.Builder().url(url).post(body.toString().toRequestBody(JSON_TYPE)).build())

    private fun call(request: Request): JsonObject =
        http.newCall(request).execute().use { response ->
            val text = response.body.string()
            if (!response.isSuccessful) {
                val reason = runCatching { json.parseToJsonElement(text).jsonObject.str("error") }.getOrNull()
                error(reason ?: "The PC answered HTTP ${response.code}")
            }
            json.parseToJsonElement(text).jsonObject
        }

    companion object {
        private const val TAG = "HubSync"
        private const val POLL_MS = 5_000L
        private const val RECENT_EVENTS = 200
        private const val HISTORY_LIMIT = 5000
        private const val UNLIKE_ACTION = "unlikeAction"
        private const val HUB_KEY = "sync.hub"
        private const val NEARBY_KEY = "sync.nearby."
        private const val NEARBY_ADDRESSES_KEY = "sync.nearby-addresses."
        private const val LINK_KEY = "sync.link."
        private const val REV_KEY = "sync.rev."
        private const val INSTALL_KEY = "sync.install"
        private const val SOUNDCLOUD_REPLAY_KEY = "sync.sc."
        private const val HUB_EVENT = "hm:"
        private val JSON_TYPE = "application/json".toMediaType()
        private val VIDEO_ID = Regex("[A-Za-z0-9_-]{11}")
        private val SOUNDCLOUD_ID = Regex("sc:[0-9]{1,20}")
        private val PLAYLIST_ID = Regex("[A-Za-z0-9_-]{1,64}")

        /** The song keys of a playlist entry, in order. */
        private fun JsonObject.keys(): List<String> = array("items").map { it.jsonObject.key() }

        /** The protocol key (`yt:<video id>`, `sc:<numeric id>`) of a track object. */
        private fun JsonObject.key(): String = "${str("source")}:${str("id")}"

        /** `100.116.121.87` or `http://host:8797/` -> `http://host:8797`. */
        fun normalized(address: String): String {
            val trimmed = address.trim().trimEnd('/')
            val withScheme = if ("://" in trimmed) trimmed else "http://$trimmed"
            val hostPart = withScheme.substringAfter("://")
            return if (':' in hostPart) withScheme else "$withScheme:8797"
        }

        /** `http://host:8797` -> `ws://host:8797/api/together`, the hub's Listen Together room. */
        fun togetherUrl(hub: String): String = hub.replaceFirst("https://", "wss://").replaceFirst("http://", "ws://") + "/api/together"

        fun syncable(songId: String) = key(songId) != null

        /** A local song id as protocol key: a YouTube video id gets `yt:`, a SoundCloud `sc:<id>` already is one. */
        fun key(songId: String): String? =
            when {
                VIDEO_ID.matches(songId) -> "yt:$songId"
                SOUNDCLOUD_ID.matches(songId) -> songId
                else -> null
            }

        /** The local song id of a protocol key, null for keys the phone does not model. */
        fun songId(key: String): String? =
            when {
                key.startsWith("yt:") -> key.removePrefix("yt:").takeIf(VIDEO_ID::matches)
                SOUNDCLOUD_ID.matches(key) -> key
                else -> null
            }

        internal fun track(song: SongItem): JsonObject? {
            if (song.isLocal) return null
            val key = key(song.id) ?: return null
            return buildJsonObject {
                put("source", key.substringBefore(':'))
                put("id", key.substringAfter(':'))
                put("title", song.title.take(500))
                put("artist", song.artists.joinToString(", ") { it.name }.take(500))
                song.album?.name?.takeIf(String::isNotBlank)?.let { put("album", it.take(500)) }
                put("duration", (song.duration ?: 0L).coerceAtLeast(0L))
                song.thumbnail?.takeIf { it.length <= 2000 }?.let { put("cover", it) }
            }
        }

        internal fun songItem(track: JsonObject): SongItem =
            SongItem(
                id = track.str("id").orEmpty().let { if (track.str("source") == "sc") soundCloudSongId(it) else it },
                title = track.str("title").orEmpty(),
                thumbnail = track.str("cover"),
                artists = track.str("artist")?.takeIf(String::isNotBlank)?.let { listOf(ArtistTiny(null, it)) }.orEmpty(),
                album = track.str("album")?.let { AlbumTiny(null, it) },
                duration = track["duration"]?.jsonPrimitive?.longOrNull?.takeIf { it > 0 },
            )

        /** [doc] as an app without SoundCloud saw it: sc: likes, downloads, playlists holding sc: songs and their plays left out. */
        fun withoutSoundCloud(doc: JsonObject): JsonObject {
            fun JsonObject.isSoundCloud() = str("source") == "sc"
            val likes = doc.obj("likes")
            val songs = likes.obj("songs").filterKeys { !it.startsWith("sc:") }
            val downloads = doc.obj("downloads").filterKeys { !it.startsWith("sc:") }
            val playlists =
                doc.obj("playlists").filterValues { entry ->
                    entry.jsonObject.array("items").none { it.jsonObject.isSoundCloud() }
                }
            val history = doc.array("history").filterNot { it.jsonObject.obj("track").isSoundCloud() }
            return JsonObject(
                doc +
                    mapOf(
                        "likes" to JsonObject(likes + ("songs" to JsonObject(songs))),
                        "downloads" to JsonObject(downloads),
                        "playlists" to JsonObject(playlists),
                        "history" to JsonArray(history),
                    ),
            )
        }

        fun emptyDoc(id: String): JsonObject =
            json(
                """{"v":1,"profile":{"id":"$id","name":"Me","photo":"","at":0},
                "likes":{"songs":{},"albums":{},"playlists":{},"artists":{}},
                "playlists":{},"history":[],"downloads":{},"settings":{}}""",
            )

        private fun json(text: String) = Json.parseToJsonElement(text).jsonObject

        private fun live(
            at: Long,
            item: JsonObject,
        ) = buildJsonObject {
            put("at", at)
            put("item", item)
        }

        private fun tombstone(at: Long) =
            buildJsonObject {
                put("at", at)
                put("deleted", true)
            }

        private fun JsonObject.obj(key: String): JsonObject = (this[key] as? JsonObject) ?: JsonObject(emptyMap())

        private fun JsonObject.array(key: String): List<JsonElement> = (this[key] as? JsonArray).orEmpty()

        private fun JsonObject.str(key: String): String? = (this[key] as? JsonPrimitive)?.contentOrNull
    }
}
