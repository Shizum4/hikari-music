/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.android.soundcloud

import com.metrolist.innertubex.extraction.StreamResolveException
import io.github.shizum4.hikarimusic.shared.model.AlbumItem
import io.github.shizum4.hikarimusic.shared.model.AlbumPage
import io.github.shizum4.hikarimusic.shared.model.AlbumTiny
import io.github.shizum4.hikarimusic.shared.model.ArtistItem
import io.github.shizum4.hikarimusic.shared.model.ArtistTiny
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.model.YTItem
import io.github.shizum4.hikarimusic.shared.soundcloud.SOUNDCLOUD_SET_PREFIX
import io.github.shizum4.hikarimusic.shared.soundcloud.SOUNDCLOUD_USER_PREFIX
import io.github.shizum4.hikarimusic.shared.soundcloud.SoundCloudArtist
import io.github.shizum4.hikarimusic.shared.soundcloud.SoundCloudSource
import io.github.shizum4.hikarimusic.shared.soundcloud.isSoundCloudId
import io.github.shizum4.hikarimusic.shared.soundcloud.soundCloudSongId
import io.github.shizum4.hikarimusic.shared.soundcloud.soundCloudTrackId
import io.github.shizum4.hikarimusic.shared.youtube.playback.PlaybackResource
import kotlinx.coroutines.async
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.longOrNull
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.RequestBody.Companion.toRequestBody
import org.schabi.newpipe.extractor.NewPipe
import org.schabi.newpipe.extractor.ServiceList
import org.schabi.newpipe.extractor.downloader.Downloader
import org.schabi.newpipe.extractor.downloader.Request
import org.schabi.newpipe.extractor.downloader.Response
import org.schabi.newpipe.extractor.exceptions.HttpResponseException
import org.schabi.newpipe.extractor.exceptions.SoundCloudGoPlusContentException
import org.schabi.newpipe.extractor.linkhandler.LinkHandler
import org.schabi.newpipe.extractor.services.soundcloud.SoundcloudParsingHelper
import org.schabi.newpipe.extractor.stream.AudioStream
import org.schabi.newpipe.extractor.stream.DeliveryMethod
import timber.log.Timber
import java.util.concurrent.TimeUnit
import okhttp3.Request as HttpRequest

/**
 * SoundCloud through NewPipeExtractor, no account. NewPipe scrapes the public client_id from
 * SoundCloud's web JS and extracts streams and links; search reads api-v2 with that client_id so
 * Go+ previews (policy SNIP) can be dropped before they reach a list, as the PC provider does.
 */
class NewPipeSoundCloud(
    private val http: OkHttpClient =
        OkHttpClient
            .Builder()
            .connectTimeout(10, TimeUnit.SECONDS)
            .readTimeout(20, TimeUnit.SECONDS)
            .build(),
) : SoundCloudSource {
    private val json = Json { ignoreUnknownKeys = true }
    private val initLock = Mutex()
    private var initialized = false

    override suspend fun search(query: String): List<SongItem> =
        io {
            parseSearch(apiGet("search/tracks", "q" to query, "limit" to SEARCH_LIMIT.toString()).jsonObject)
        }

    override suspend fun searchCollections(query: String): List<YTItem> =
        io {
            kotlinx.coroutines.supervisorScope {
                val users = async { searchCollection("search/users", query, ::parseUser) }
                val albums = async { searchCollection("search/albums", query, ::parseSet) }
                users.await() + albums.await()
            }
        }

    private fun <T : YTItem> searchCollection(path: String, query: String, parse: (JsonObject) -> T?): List<T> =
        try {
            collection(apiGet(path, "q" to query, "limit" to "10")).mapNotNull(parse)
        } catch (error: Exception) {
            if (error is kotlinx.coroutines.CancellationException) throw error
            Timber.tag(TAG).w("SoundCloud %s failed: %s", path, error.javaClass.simpleName)
            emptyList()
        }

    override suspend fun permalink(id: String): String? =
        io {
            val path = when {
                id.startsWith(SOUNDCLOUD_USER_PREFIX) -> "users/" + id.removePrefix(SOUNDCLOUD_USER_PREFIX)
                id.startsWith(SOUNDCLOUD_SET_PREFIX) -> "playlists/" + id.removePrefix(SOUNDCLOUD_SET_PREFIX)
                isSoundCloudId(id) -> "tracks/" + soundCloudTrackId(id)
                else -> return@io null
            }
            try {
                val raw = apiGet(path).jsonObject
                // api-v2 permalink_url for sets can carry words the set does not resolve to; rebuild it from parts.
                val setUrl =
                    if (id.startsWith(SOUNDCLOUD_SET_PREFIX)) {
                        val owner = (raw["user"] as? JsonObject)?.str("permalink")
                        val slug = raw.str("permalink")
                        if (owner != null && slug != null) "https://soundcloud.com/$owner/sets/$slug" else null
                    } else {
                        null
                    }
                setUrl ?: raw.str("permalink_url")?.takeIf(::isSoundCloudLink)
            } catch (error: Exception) {
                if (error is kotlinx.coroutines.CancellationException) throw error
                null
            }
        }

    override suspend fun artist(id: String): SoundCloudArtist =
        io {
            val userId = id.removePrefix(SOUNDCLOUD_USER_PREFIX)
            val artist = parseUser(apiGet("users/$userId").jsonObject) ?: error("SoundCloud user $userId not found")
            val sets = collection(apiGet("users/$userId/playlists", "limit" to "200"))
            val (albums, playlists) = sets.partition { (it["is_album"] as? JsonPrimitive)?.booleanOrNull == true }
            val tracks =
                try {
                    parseTracks(collection(apiGet("users/$userId/tracks", "limit" to "200")))
                } catch (error: Exception) {
                    if (error is kotlinx.coroutines.CancellationException) throw error
                    Timber.tag(TAG).w("SoundCloud user tracks failed: %s", error.javaClass.simpleName)
                    emptyList()
                }
            SoundCloudArtist(artist, tracks, albums.mapNotNull(::parseSet), playlists.mapNotNull(::parseSet))
        }

    override suspend fun set(id: String): AlbumPage =
        io {
            val setId = id.removePrefix(SOUNDCLOUD_SET_PREFIX)
            val set = apiGet("playlists/$setId").jsonObject
            val album = parseSet(set) ?: error("SoundCloud set $setId not found")
            // Sets carry full data for their first few tracks only; the rest are ids, filled in 50 at a time.
            val raw = (set["tracks"] as? JsonArray).orEmpty().filterIsInstance<JsonObject>()
            val filled =
                raw
                    .filter { it["title"] == null }
                    .mapNotNull { it.long("id") }
                    .chunked(50)
                    .flatMap { ids -> (apiGet("tracks", "ids" to ids.joinToString(",")) as? JsonArray).orEmpty() }
                    .filterIsInstance<JsonObject>()
                    .associateBy { it.long("id") }
            val songs = parseTracks(raw.map { track -> if (track["title"] == null) filled[track.long("id")] ?: track else track })
            AlbumPage(album.copy(thumbnail = album.thumbnail ?: songs.firstOrNull()?.thumbnail, songCount = songs.size), songs)
        }

    /** A GET on api-v2 with the scraped client_id (refreshed once on an auth failure). */
    private fun apiGet(
        path: String,
        vararg params: Pair<String, String>,
    ): JsonElement =
        withClientIdRetry { clientId ->
            val url =
                (SoundcloudParsingHelper.SOUNDCLOUD_API_V2_URL + path)
                    .toHttpUrl()
                    .newBuilder()
                    .apply { params.forEach { (key, value) -> addQueryParameter(key, value) } }
                    .addQueryParameter("client_id", clientId)
                    .build()
            json.parseToJsonElement(NewPipe.getDownloader().get(url.toString()).ensureSuccessResponseCode().responseBody())
        }

    override suspend fun stream(songId: String): PlaybackResource =
        io {
            require(isSoundCloudId(songId))
            val extractor =
                try {
                    withClientIdRetry { clientId ->
                        val id = soundCloudTrackId(songId)
                        val lookup = (API_TRACK_URL + id).toHttpUrl().newBuilder().addQueryParameter("client_id", clientId).build()
                        val body = NewPipe.getDownloader().get(lookup.toString()).ensureSuccessResponseCode().responseBody()
                        val permalink = json.parseToJsonElement(body).jsonObject.str("permalink_url")
                        if (permalink == null || !isSoundCloudLink(permalink)) {
                            throw StreamResolveException(
                                reason = StreamResolveException.Reason.UNAVAILABLE,
                                message = "SoundCloud track has no permalink",
                            )
                        }
                        ServiceList.SoundCloud.getStreamExtractor(LinkHandler(permalink, permalink, id)).also { it.fetchPage() }
                    }
                } catch (e: SoundCloudGoPlusContentException) {
                    throw StreamResolveException(reason = StreamResolveException.Reason.UNAVAILABLE, message = "SoundCloud Go+ only", cause = e)
                }
            val audio =
                pickStream(extractor.audioStreams)
                    ?: throw StreamResolveException(
                        reason = StreamResolveException.Reason.NO_PLAYABLE_STREAM,
                        message = "No SoundCloud stream",
                    )
            val hls = audio.deliveryMethod == DeliveryMethod.HLS
            PlaybackResource(
                videoId = songId,
                url = audio.content,
                headers = emptyMap(),
                loudnessDb = null,
                expiresAt = null,
                mimeType = if (hls) HLS_MIME else audio.format?.mimeType,
                bitrate = audio.averageBitrate.takeIf { it > 0 }?.times(1000),
                durationSeconds = extractor.length.takeIf { it > 0 },
                clientName = CLIENT_NAME,
                profileId = CLIENT_NAME,
                requireBoundedRange = false,
            )
        }

    override suspend fun resolve(url: String): YTItem? =
        io {
            if (!isSoundCloudLink(url)) return@io null
            try {
                val canonical = url.toHttpUrl().newBuilder().query(null).fragment(null).build()
                var resolved: JsonObject? = null
                for (candidate in setResolveCandidates(canonical)) {
                    resolved =
                        try {
                            apiGet("resolve", "url" to candidate.toString()).jsonObject
                        } catch (error: Exception) {
                            if (error is kotlinx.coroutines.CancellationException) throw error
                            Timber.tag(TAG).w("SoundCloud link candidate failed: %s", error.javaClass.simpleName)
                            null
                        }
                    if (resolved != null) break
                }
                val item = resolved ?: return@io null
                when (item.str("kind")) {
                    "track" -> parseTracks(listOf(item)).firstOrNull()
                    "playlist" -> parseSet(item)
                    "user" -> parseUser(item)
                    else -> null
                }
            } catch (error: Exception) {
                if (error is kotlinx.coroutines.CancellationException) throw error
                Timber.tag(TAG).w("SoundCloud link resolution failed: %s", error.javaClass.simpleName)
                null
            }
        }

    private suspend fun <T> io(block: suspend () -> T): T =
        withContext(Dispatchers.IO) {
            initLock.withLock {
                if (!initialized) {
                    NewPipe.init(OkHttpDownloader(http))
                    initialized = true
                }
            }
            block()
        }

    private inline fun <T> withClientIdRetry(block: (String) -> T): T {
        val id = clientId()
        return try {
            block(id)
        } catch (e: Exception) {
            if (e is SoundCloudGoPlusContentException || !isAuthFailure(e)) throw e
            block(clientId(rejected = id))
        }
    }

    private fun isAuthFailure(error: Throwable): Boolean =
        generateSequence(error) { it.cause }.any { cause ->
            val message = cause.message.orEmpty()
            "401" in message || "403" in message
        }

    // NewPipe 0.27.1 searches just the first 50 KB of each bundle for one spelling.
    // Seed the same field so its link and stream extractors use the discovered ID too.
    private fun clientId(rejected: String? = null): String =
        synchronized(SoundcloudParsingHelper::class.java) {
            val field = SoundcloudParsingHelper::class.java.getDeclaredField("clientId").apply { isAccessible = true }
            val cached = field.get(null) as? String
            if (cached != null && cached != rejected) return@synchronized cached
            val downloader = NewPipe.getDownloader()
            val page = downloader.get("https://soundcloud.com/").ensureSuccessResponseCode().responseBody()
            val scripts = SCRIPT_URL.findAll(page).map { it.groupValues[1] }.toList()
            val id = scripts.asReversed().take(12).firstNotNullOfOrNull { script ->
                try {
                    parseClientId(downloader.get(script).ensureSuccessResponseCode().responseBody())
                } catch (_: HttpResponseException) {
                    null
                } catch (_: java.io.IOException) {
                    null
                }
            } ?: error("SoundCloud client ID was absent from the public scripts")
            field.set(null, id)
            id
        }

    private class OkHttpDownloader(
        private val http: OkHttpClient,
    ) : Downloader() {
        override fun execute(request: Request): Response {
            val body = request.dataToSend()?.toRequestBody()
            val builder =
                HttpRequest
                    .Builder()
                    .url(request.url())
                    .method(request.httpMethod(), body)
                    .header("User-Agent", USER_AGENT)
            request.headers().forEach { (name, values) ->
                builder.removeHeader(name)
                values.forEach { builder.addHeader(name, it) }
            }
            http.newCall(builder.build()).execute().use { response ->
                return Response(
                    response.code,
                    response.message,
                    response.headers.toMultimap(),
                    response.body.string(),
                    response.request.url.toString(),
                )
            }
        }
    }

    companion object {
        private val SCRIPT_URL = Regex("""<script\b[^>]*\bsrc=["'](https://a-v2\.sndcdn\.com/[^"'<>]+\.js)["']""")
        private val CLIENT_ID = Regex("""\bclient_id["']?\s*:\s*["']([a-zA-Z0-9]{32})["']""")

        internal fun parseClientId(script: String): String? = CLIENT_ID.find(script)?.groupValues?.get(1)

        /** Set links can carry title words that the stored slug lacks; retry with trailing words dropped. */
        internal fun setResolveCandidates(url: HttpUrl): List<HttpUrl> {
            val segments = url.pathSegments
            val slug = segments.lastOrNull()?.takeIf(String::isNotEmpty) ?: return listOf(url)
            if (segments.size < 2 || segments[segments.size - 2] != "sets") return listOf(url)
            val candidates = mutableListOf(url)
            var shorter = slug
            repeat(3) {
                if ('-' !in shorter) return@repeat
                shorter = shorter.substringBeforeLast('-')
                candidates += url.newBuilder().removePathSegment(segments.size - 1).addPathSegment(shorter).build()
            }
            return candidates
        }

        private const val TAG = "SoundCloud"
        private const val CLIENT_NAME = "soundcloud"
        private const val SEARCH_LIMIT = 30
        private const val HLS_MIME = "application/x-mpegURL"
        private const val API_TRACK_URL = "https://api-v2.soundcloud.com/tracks/"
        private const val USER_AGENT = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0"

        /** Progressive first (downloadable as a file), then HLS (playable only); highest bitrate within each. */
        internal fun pickStream(streams: List<AudioStream>): AudioStream? =
            streams
                .filter { it.isUrl }
                .sortedWith(
                    compareBy<AudioStream> { it.deliveryMethod != DeliveryMethod.PROGRESSIVE_HTTP }
                        .thenByDescending { it.averageBitrate },
                ).firstOrNull()

        /** Tracks from api-v2 `search/tracks`, without Go+ previews, blocked or unstreamable ones. */
        internal fun parseSearch(response: JsonObject): List<SongItem> = parseTracks(collection(response))

        private fun collection(response: JsonElement): List<JsonObject> =
            ((response as? JsonObject)?.get("collection") as? JsonArray).orEmpty().filterIsInstance<JsonObject>()

        private fun JsonObject.long(key: String): Long? = (this[key] as? JsonPrimitive)?.longOrNull

        private fun String.large(): String = replace("-large.", "-t500x500.")

        /** An api-v2 user as an artist with an `sc:user:` id. */
        internal fun parseUser(user: JsonObject): ArtistItem? {
            val id = user.long("id") ?: return null
            return ArtistItem(
                id = SOUNDCLOUD_USER_PREFIX + id,
                title = user.str("username")?.takeIf(String::isNotBlank) ?: return null,
                thumbnail = user.str("avatar_url")?.large(),
                description = user.str("description")?.takeIf(String::isNotBlank),
            )
        }

        /** An api-v2 set (album or playlist) as an album with an `sc:set:` id. */
        internal fun parseSet(set: JsonObject): AlbumItem? {
            val id = set.long("id") ?: return null
            val user = set["user"] as? JsonObject
            val firstArtwork = ((set["tracks"] as? JsonArray)?.firstOrNull() as? JsonObject)?.str("artwork_url")
            return AlbumItem(
                id = SOUNDCLOUD_SET_PREFIX + id,
                title = set.str("title")?.takeIf(String::isNotBlank) ?: return null,
                thumbnail = (set.str("artwork_url") ?: firstArtwork ?: user?.str("avatar_url"))?.large(),
                artists = listOfNotNull(user?.let { owner -> owner.str("username")?.let { ArtistTiny(owner.long("id")?.let { SOUNDCLOUD_USER_PREFIX + it }, it) } }),
                year = (set.str("release_date") ?: set.str("published_at") ?: set.str("created_at"))?.take(4),
                songCount = (set["track_count"] as? JsonPrimitive)?.intOrNull,
                type = set.str("set_type")?.takeIf(String::isNotBlank)?.replaceFirstChar(Char::uppercase),
            )
        }

        /** Tracks without Go+ previews, blocked or unstreamable ones; the artist links to the uploader's `sc:user:` page. */
        internal fun parseTracks(tracks: List<JsonObject>): List<SongItem> =
            tracks.mapNotNull { element ->
                val track = element
                if (track.str("kind") != "track") return@mapNotNull null
                if (track.str("policy") !in PLAYABLE_POLICIES) return@mapNotNull null
                if ((track["streamable"] as? JsonPrimitive)?.booleanOrNull == false) return@mapNotNull null
                val transcodings = ((track["media"] as? JsonObject)?.get("transcodings") as? JsonArray).orEmpty()
                val full =
                    transcodings.any {
                        (it as? JsonObject)?.get("snipped")?.let { snipped -> (snipped as? JsonPrimitive)?.booleanOrNull } != true
                    }
                if (!full) return@mapNotNull null
                val id = track.long("id") ?: return@mapNotNull null
                val user = track["user"] as? JsonObject
                // Label uploads name the real artist and album here; the uploader handle is only a fallback.
                val publisher = track["publisher_metadata"] as? JsonObject
                val artist = publisher?.str("artist")?.takeIf { it.isNotBlank() } ?: user?.str("username")
                SongItem(
                    id = soundCloudSongId(id.toString()),
                    title = track.str("title") ?: return@mapNotNull null,
                    thumbnail = (track.str("artwork_url") ?: user?.str("avatar_url"))?.large(),
                    artists = listOfNotNull(artist?.let { ArtistTiny(user?.long("id")?.let { SOUNDCLOUD_USER_PREFIX + it }, it) }),
                    album = (publisher?.str("album_title") ?: publisher?.str("release_title"))?.takeIf { it.isNotBlank() }?.let { AlbumTiny(null, it) },
                    duration = (track["full_duration"] as? JsonPrimitive ?: track["duration"] as? JsonPrimitive)?.longOrNull?.div(1000)?.takeIf { it > 0 },
                )
            }

        private val PLAYABLE_POLICIES = setOf("ALLOW", "MONETIZE")

        private fun JsonObject.str(key: String): String? = (this[key] as? JsonPrimitive)?.contentOrNull
    }
}

private val SOUNDCLOUD_HOSTS = setOf("soundcloud.com", "www.soundcloud.com", "m.soundcloud.com", "on.soundcloud.com")

/** soundcloud.com and on.soundcloud.com links the app opens (the manifest routes them here). */
fun isSoundCloudLink(raw: String): Boolean {
    val url = raw.toHttpUrlOrNull() ?: return false
    return url.isHttps && url.port == 443 && url.username.isEmpty() && url.password.isEmpty() &&
        url.host in SOUNDCLOUD_HOSTS && url.pathSegments.any { it.isNotEmpty() }
}
