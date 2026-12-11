// SoundCloudLink.kt

package com.mochyy.mochymusic.importer

import com.mochyy.mochymusic.module.catalog.CatalogArtistRef
import com.mochyy.mochymusic.module.catalog.SongItem
import com.music.innertube.NewPipeExtractor
import io.ktor.client.statement.bodyAsText
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.schabi.newpipe.extractor.ServiceList
import org.schabi.newpipe.extractor.linkhandler.LinkHandler
import org.schabi.newpipe.extractor.stream.AudioStream
import org.schabi.newpipe.extractor.stream.DeliveryMethod
import java.io.IOException
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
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

    suspend fun searchTracks(query: String): List<SongItem> {
        val response = api("$API/search/tracks?q=${URLEncoder.encode(query, "UTF-8")}&limit=30").obj()
        return response?.get("collection").array().mapNotNull { entry ->
            val track = entry.obj()?.takeIf { it.isPlayableTrack() } ?: return@mapNotNull null
            val id = track.long("id") ?: return@mapNotNull null
            val title = track.string("title") ?: return@mapNotNull null
            val user = track["user"].obj()
            val metadata = track["publisher_metadata"].obj()
            val artist = metadata?.string("artist")?.takeIf(String::isNotBlank) ?: user?.string("username")
            SongItem(
                id = "$TRACK_PREFIX$id",
                title = title,
                artists = listOfNotNull(artist?.let { CatalogArtistRef(it) }),
                duration = (track.long("full_duration") ?: track.long("duration"))?.div(1000)?.toInt(),
                thumbnail = (track.string("artwork_url") ?: user?.string("avatar_url"))
                    ?.replace("-large.", "-t500x500.").orEmpty(),
                externalShareUrl = track.string("permalink_url"),
            )
        }.distinctBy { it.id }
    }

    suspend fun resolveAudio(mediaId: String, progressiveOnly: Boolean = false): AudioStream = withContext(Dispatchers.IO) {
        val id = mediaId.removePrefix(TRACK_PREFIX).toLongOrNull()
            ?: throw IOException("Invalid SoundCloud track ID")
        val track = api("$API/tracks/$id").obj()?.takeIf { it.isPlayableTrack() }
            ?: throw IOException("This SoundCloud track is unavailable")
        val url = track.string("permalink_url")?.takeIf { it.startsWith("https://soundcloud.com/") }
            ?: throw IOException("SoundCloud did not provide a track link")
        NewPipeExtractor.init()
        val extractor = ServiceList.SoundCloud.getStreamExtractor(LinkHandler(url, url, id.toString()))
        extractor.fetchPage()
        extractor.audioStreams.asSequence()
            .filter { stream ->
                stream.isUrl && (stream.deliveryMethod == DeliveryMethod.PROGRESSIVE_HTTP ||
                    (!progressiveOnly && stream.deliveryMethod == DeliveryMethod.HLS))
            }
            .sortedWith(compareBy<AudioStream> { it.deliveryMethod != DeliveryMethod.PROGRESSIVE_HTTP }
                .thenByDescending { it.averageBitrate })
            .firstOrNull() ?: throw IOException(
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
    private suspend fun readTracks(entries: List<JsonElement>, album: String?): List<ImportedTrack> {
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
        return entries.mapNotNull { element -> element.obj()?.idString("id")?.let(full::get)?.toTrack(album) }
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
