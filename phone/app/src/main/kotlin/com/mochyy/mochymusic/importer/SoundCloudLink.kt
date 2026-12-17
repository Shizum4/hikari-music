// SoundCloudLink.kt

package com.mochyy.mochymusic.importer

import com.mochyy.mochymusic.module.catalog.AlbumItem
import com.mochyy.mochymusic.module.catalog.ArtistItem
import com.mochyy.mochymusic.module.catalog.CatalogArtistRef
import com.mochyy.mochymusic.module.catalog.PlaylistItem
import com.mochyy.mochymusic.module.catalog.SongItem
import io.ktor.client.statement.bodyAsText
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.IOException
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

/** reads a public soundcloud playlist or album through the api its own website uses, with the client id that website hands every visitor */
internal object SoundCloudLink {

    private const val API = "https://api-v2.soundcloud.com"
    // preserves optional private secret token (e.g. /user/sets/my-set/s-AbCdEf12345)
    private val SET_REGEX = Regex("""soundcloud\.com/([^/?#]+)/sets/([^/?#]+)(?:/(s-[A-Za-z0-9_-]+))?""")
    private val CLIENT_ID_REGEX = Regex("""(?:client_?id["']?\s*[:=]\s*["']?)([A-Za-z0-9]{20,40})""", RegexOption.IGNORE_CASE)
    private val ASSET_SCRIPT_REGEX = Regex("""https://a-v2\.sndcdn\.com/assets/[^"'\s]+\.js""")

    // soundcloud only sends a playlist's first few songs whole, the rest are ids to look up in batches this big
    private const val TRACK_BATCH = 50

    // the id stays good for weeks, so one read per run is plenty; a 401 means it changed and it's read again
    @Volatile private var clientId: String? = null

    const val TRACK_PREFIX = "sc:"
    const val PROVIDER_NAME = "SoundCloud"

    // the soundcloud.com page of each track seen so far, so sharing one never has to guess a link
    private val permalinks = java.util.concurrent.ConcurrentHashMap<String, String>()

    /** the page of a track seen this run, null when it hasn't been */
    fun cachedPermalink(mediaId: String): String? = permalinks[mediaId]

    /** the page of a track, asked of soundcloud when this run hasn't seen it */
    suspend fun permalink(mediaId: String): String? {
        permalinks[mediaId]?.let { return it }
        val id = mediaId.removePrefix(TRACK_PREFIX).toLongOrNull() ?: return null
        val url = runCatching { api("$API/tracks/$id").obj()?.string("permalink_url") }.getOrNull()
            ?.takeIf { it.startsWith("https://soundcloud.com/") } ?: return null
        permalinks[mediaId] = url
        return url
    }

    /** what a soundcloud link points at: one track to play, or an album, playlist or artist with a page of its own */
    sealed interface Target {
        data class Track(val song: SongItem) : Target
        data class Page(val kind: String, val id: String) : Target
    }

    /** reads a soundcloud link, a short on.soundcloud.com one too, into what it opens, null when it isn't something playable */
    suspend fun target(link: String): Target? = withContext(Dispatchers.IO) {
        var page = link.trim().substringBefore('#')
        if (Regex("^https?://on\\.soundcloud\\.com/", RegexOption.IGNORE_CASE).containsMatchIn(page)) {
            page = runCatching {
                val connection = URL(page).openConnection() as HttpURLConnection
                connection.instanceFollowRedirects = true
                connection.connectTimeout = 8000
                connection.readTimeout = 8000
                try { connection.connect(); connection.url.toString() } finally { connection.disconnect() }
            }.getOrDefault(page)
        }
        page = page.substringBefore('?')
        if (!Regex("^https?://(www\\.|m\\.)?soundcloud\\.com/[^/]+", RegexOption.IGNORE_CASE).containsMatchIn(page)) return@withContext null
        val found = runCatching { api("$API/resolve?url=${URLEncoder.encode(page, "UTF-8")}").obj() }.getOrNull() ?: return@withContext null
        when (found.string("kind")) {
            "track" -> found.toSongItem()?.let { Target.Track(it) }
            "playlist" -> found.idString("id")?.let { id ->
                val album = (found["is_album"] as? JsonPrimitive)?.booleanOrNull == true
                Target.Page(if (album) ALBUM else PLAYLIST, id)
            }
            "user" -> found.idString("id")?.let { Target.Page(ARTIST, it) }
            else -> null
        }
    }

    suspend fun searchTracks(query: String): List<SongItem> {
        val response = api("$API/search/tracks?q=${URLEncoder.encode(query, "UTF-8")}&limit=30").obj()
        return response?.get("collection").array().mapNotNull { entry ->
            entry.obj()?.takeIf { it.isPlayableTrack() }?.toSongItem()
        }.distinctBy { it.id }
    }

    // ---- albums, playlists and artists, which carry their own "sc:kind:id" ids so the app knows to open them here ----

    const val ALBUM = "album"
    const val PLAYLIST = "playlist"
    const val ARTIST = "artist"

    /** the kind and soundcloud id inside a "sc:album:123" style id, or null for anything else */
    fun collectionOf(id: String): Pair<String, String>? {
        val parts = id.split(':')
        if (parts.size != 3 || parts[0] != "sc" || parts[1] !in setOf(ALBUM, PLAYLIST, ARTIST)) return null
        return parts[1] to parts[2]
    }

    suspend fun searchAlbums(query: String): List<AlbumItem> =
        search("albums", query).mapNotNull { set ->
            val id = set.long("id") ?: return@mapNotNull null
            val title = set.string("title") ?: return@mapNotNull null
            val artist = set["user"].obj()?.string("username")
            AlbumItem(
                browseId = "sc:$ALBUM:$id",
                playlistId = "sc:$ALBUM:$id",
                title = title,
                artists = listOfNotNull(artist?.let { CatalogArtistRef(it) }),
                year = set.string("release_date")?.take(4)?.toIntOrNull(),
                thumbnail = set.cover().orEmpty(),
                externalShareUrl = set.string("permalink_url"),
            )
        }

    suspend fun searchPlaylists(query: String): List<PlaylistItem> =
        search("playlists_without_albums", query).mapNotNull { set ->
            val id = set.long("id") ?: return@mapNotNull null
            val title = set.string("title") ?: return@mapNotNull null
            val count = set.long("track_count")
            PlaylistItem(
                id = "sc:$PLAYLIST:$id",
                title = title,
                author = set["user"].obj()?.string("username")?.let { CatalogArtistRef(it) },
                songCountText = count?.let { "$it songs" },
                thumbnail = set.cover(),
                externalShareUrl = set.string("permalink_url"),
            )
        }

    suspend fun searchArtists(query: String): List<ArtistItem> =
        search("users", query).mapNotNull { user ->
            val id = user.long("id") ?: return@mapNotNull null
            val name = user.string("username") ?: return@mapNotNull null
            ArtistItem(
                id = "sc:$ARTIST:$id",
                title = name,
                thumbnail = user.string("avatar_url")?.replace("-large.", "-t500x500."),
                externalShareUrl = user.string("permalink_url"),
            )
        }

    private suspend fun search(kind: String, query: String, limit: Int = 12): List<JsonObject> =
        api("$API/search/$kind?q=${URLEncoder.encode(query, "UTF-8")}&limit=$limit").obj()
            ?.get("collection").array().mapNotNull { it.obj() }

    /** what a soundcloud album, playlist or artist page shows */
    class Collection(
        val title: String,
        val subtitle: String?,
        val cover: String?,
        val shareUrl: String?,
        val tracks: List<SongItem>,
        /** albums and playlists can be saved into the library like a pasted link, an artist's top songs can't */
        val saveable: Boolean,
    )

    suspend fun collection(kind: String, id: String): Collection {
        if (kind == ARTIST) {
            val user = api("$API/users/$id").obj() ?: throw LinkImportException("SoundCloud sent something we couldn't read.")
            val tracks = api("$API/users/$id/tracks?limit=50").obj()?.get("collection").array()
                .mapNotNull { it.obj()?.takeIf { track -> track.isPlayableTrack() }?.toSongItem() }
                .ifEmpty {
                    api("$API/users/$id/toptracks?limit=50").obj()?.get("collection").array()
                        .mapNotNull { it.obj()?.takeIf { track -> track.isPlayableTrack() }?.toSongItem() }
                }
            return Collection(
                title = user.string("username") ?: "SoundCloud artist",
                subtitle = user.long("followers_count")?.let { "$it followers" },
                cover = user.string("avatar_url")?.replace("-large.", "-t500x500."),
                shareUrl = user.string("permalink_url"),
                tracks = tracks,
                saveable = false,
            )
        }
        val set = api("$API/playlists/$id").obj() ?: throw LinkImportException("SoundCloud sent something we couldn't read.")
        val tracks = readTrackObjects(set["tracks"].array()).mapNotNull { it.toSongItem() }
        return Collection(
            title = set.string("title") ?: "SoundCloud playlist",
            subtitle = set["user"].obj()?.string("username"),
            cover = set.cover() ?: tracks.firstOrNull()?.thumbnail?.takeIf { it.isNotBlank() },
            shareUrl = set.string("permalink_url"),
            tracks = tracks,
            saveable = true,
        )
    }

    private fun JsonObject.cover(): String? =
        (string("artwork_url") ?: this["user"].obj()?.string("avatar_url"))?.replace("-large.", "-t500x500.")

    private fun JsonObject.toSongItem(): SongItem? {
        val id = long("id") ?: return null
        val title = string("title") ?: return null
        val user = this["user"].obj()
        val metadata = this["publisher_metadata"].obj()
        val artist = metadata?.string("artist")?.takeIf(String::isNotBlank) ?: user?.string("username")
        string("permalink_url")?.let { permalinks["$TRACK_PREFIX$id"] = it }
        return SongItem(
            id = "$TRACK_PREFIX$id",
            title = title,
            artists = listOfNotNull(artist?.let { CatalogArtistRef(it) }),
            duration = (long("full_duration") ?: long("duration"))?.div(1000)?.toInt(),
            thumbnail = cover().orEmpty(),
            externalShareUrl = string("permalink_url"),
        )
    }

    /** where a soundcloud track plays from, [hls] telling the player which kind of address [content] is */
    class ResolvedAudio(val content: String, val hls: Boolean)

    // read straight from soundcloud's own api, the way its website plays a song: newpipe's copy of this went blind when soundcloud changed its pages and left every song silent
    suspend fun resolveAudio(mediaId: String, progressiveOnly: Boolean = false): ResolvedAudio = withContext(Dispatchers.IO) {
        val id = mediaId.removePrefix(TRACK_PREFIX).toLongOrNull()
            ?: throw IOException("Invalid SoundCloud track ID")
        val track = api("$API/tracks/$id").obj()?.takeIf { it.isPlayableTrack() }
            ?: throw IOException("This SoundCloud track is unavailable")
        val authorization = track.string("track_authorization")
        val formats = track["media"].obj()?.get("transcodings").array().mapNotNull { it.obj() }
            .filter { (it["snipped"] as? JsonPrimitive)?.booleanOrNull != true }
            .mapNotNull { format ->
                val protocol = format["format"].obj()?.string("protocol") ?: return@mapNotNull null
                val url = format.string("url") ?: return@mapNotNull null
                val mime = format["format"].obj()?.string("mime_type").orEmpty()
                Triple(protocol, url, mime)
            }
            .filter { (protocol, _, _) -> protocol == "progressive" || (!progressiveOnly && protocol == "hls") }
            // a file first, then a stream; the plain mp3 or aac before the opus one a few phones can't decode
            .sortedWith(compareBy({ it.first != "progressive" }, { "opus" in it.third }))
        for ((protocol, url, _) in formats) {
            val separator = if ('?' in url) "&" else "?"
            val answer = runCatching {
                api("$url${separator}track_authorization=${authorization.orEmpty()}").obj()?.string("url")
            }.getOrNull()?.takeIf { it.startsWith("http") } ?: continue
            return@withContext ResolvedAudio(answer, hls = protocol == "hls")
        }
        throw IOException(
            if (progressiveOnly) "This SoundCloud track can only be streamed" else "SoundCloud did not provide an audio stream",
        )
    }

    private fun JsonObject.isPlayableTrack(): Boolean =
        string("kind") == "track" &&
            string("policy") in setOf("ALLOW", "MONETIZE") &&
            (get("streamable") as? JsonPrimitive)?.booleanOrNull != false &&
            get("media").obj()?.get("transcodings").array().any { item ->
                val format = item.obj() ?: return@any false
                (format["snipped"] as? JsonPrimitive)?.booleanOrNull != true
            }

    suspend fun fetch(url: String): ParsedImport {
        val match = SET_REGEX.find(url) ?: throw LinkImportException("Paste a SoundCloud playlist or album link.")
        val user = match.groupValues[1]
        val set = match.groupValues[2]
        val secret = match.groupValues[3].takeIf { it.isNotBlank() }
        val page = buildString {
            append("https://soundcloud.com/$user/sets/$set")
            if (secret != null) append("/$secret")
        }
        val playlist = api("$API/resolve?url=${URLEncoder.encode(page, "UTF-8")}") as? JsonObject
            ?: throw LinkImportException("SoundCloud sent something we couldn't read.")

        val name = playlist.string("title") ?: "SoundCloud playlist"
        val entries = playlist["tracks"].array()
        val isAlbum = (playlist["is_album"] as? JsonPrimitive)?.booleanOrNull == true
        val tracks = readTracks(entries, album = if (isAlbum) name else null)
        if (tracks.isEmpty()) throw LinkImportException("That SoundCloud playlist has no songs we can read.")

        val cover = (playlist.string("artwork_url") ?: entries.firstNotNullOfOrNull { it.obj()?.string("artwork_url") })
            ?.replace("-large.", "-t500x500.")
        val origin = PlaylistOrigin(
            remoteId = playlist.idString("id"),
            remoteUrl = playlist.string("permalink_url") ?: page,
            author = playlist["user"].obj()?.toAuthor(),
        )
        return ParsedImport(
            likedSongs = emptyList(),
            playlists = mapOf(name to tracks),
            provider = ImportSource.SOUNDCLOUD,
            playlistCovers = if (cover != null) mapOf(name to cover) else emptyMap(),
            playlistOrigins = mapOf(name to origin),
        )
    }

    /** the songs in playlist order, looking up the ones soundcloud only sent as ids */
    private suspend fun readTracks(entries: List<JsonElement>, album: String?): List<ImportedTrack> =
        readTrackObjects(entries).mapNotNull { it.toTrack(album) }

    /** the tracks of a playlist as full objects in playlist order, looking up the ones soundcloud only sent as ids */
    private suspend fun readTrackObjects(entries: List<JsonElement>): List<JsonObject> {
        val full = HashMap<String, JsonObject>()
        val missing = mutableListOf<String>()
        entries.forEach { element ->
            val obj = element.obj() ?: return@forEach
            val id = obj.idString("id") ?: return@forEach
            if (obj.string("title") != null) full[id] = obj else missing += id
        }
        missing.chunked(TRACK_BATCH).forEach { ids ->
            (api("$API/tracks?ids=${ids.joinToString(",")}") as? JsonArray).orEmpty().forEach { element ->
                val obj = element.obj() ?: return@forEach
                obj.idString("id")?.let { full[it] = obj }
            }
        }
        // a removed or blocked song never comes back from the lookup, so it's just left out
        return entries.mapNotNull { element -> element.obj()?.idString("id")?.let(full::get) }
    }

    private fun JsonObject.toTrack(album: String?): ImportedTrack? {
        val title = string("title") ?: return null
        // the label's credit is the real artist when there is one, the uploader is often a fan channel
        val artist = this["publisher_metadata"].obj()?.string("artist") ?: this["user"].obj()?.string("username")
        return ImportedTrack(title = title, artist = artist.orEmpty(), album = album, durationMs = long("duration"))
    }

    private fun JsonObject.toAuthor(): PlaylistAuthor? {
        val name = string("username") ?: return null
        return PlaylistAuthor(
            name = name,
            avatarUrl = string("avatar_url")?.replace("-large.", "-t300x300."),
            profileUrl = string("permalink_url"),
        )
    }

    /** a call to soundcloud's api, reading a fresh client id once if the one we had stopped working */
    private suspend fun api(url: String): JsonElement {
        repeat(2) { attempt ->
            val id = clientId ?: readClientId()
            val separator = if ('?' in url) "&" else "?"
            val response = LinkImporter.get("$url${separator}client_id=$id")
            when (response.status.value) {
                in 200..299 -> return LinkImporter.json.parseToJsonElement(response.bodyAsText())
                401, 403 -> if (attempt == 0) clientId = null
                404 -> throw LinkImportException("That SoundCloud playlist is private or doesn't exist.")
                429 -> throw LinkImportException("SoundCloud is rate-limiting us. Try again in a minute.")
                else -> throw LinkImportException("SoundCloud answered with an error (${response.status.value}).")
            }
        }
        throw LinkImportException("SoundCloud didn't let us in. Try again in a bit.")
    }

    private suspend fun readClientId(): String {
        val home = LinkImporter.getOk("https://soundcloud.com/", "SoundCloud")
        CLIENT_ID_REGEX.find(home)?.groupValues?.get(1)?.let {
            clientId = it
            return it
        }
        // SoundCloud regularly moves client_id out of inline HTML into external asset bundles
        val scripts = ASSET_SCRIPT_REGEX.findAll(home).map { it.value }.distinct().toList().takeLast(6)
        for (scriptUrl in scripts.asReversed()) {
            val js = runCatching { LinkImporter.getOk(scriptUrl, "SoundCloud") }.getOrNull() ?: continue
            CLIENT_ID_REGEX.find(js)?.groupValues?.get(1)?.let {
                clientId = it
                return it
            }
        }
        throw LinkImportException("SoundCloud changed its page, so we can't read links from it right now.")
    }
}
