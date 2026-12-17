// reads Spotify's catalogue and the signed-in account's library through the app protocols (search, saved songs, playlists), after Melo (github.com/aarush-io/melo, GPL-3.0)

package com.mochyy.mochymusic.spotify.account

import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.math.BigInteger
import java.util.Locale
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/** a Spotify song as the catalogue describes it */
internal data class SpotifyTrack(
    val uri: String,
    val title: String,
    val artist: String,
    val album: String?,
    val durationMs: Long,
    val imageUrl: String?,
    val isrc: String? = null,
)

internal data class SpotifyPlaylistEntry(val uri: String, val name: String, val trackCount: Int?, val owner: String?, val imageUrl: String?)

internal class SpotifyCatalogClient(private val session: SpotifySession) {
    private val cache = ConcurrentHashMap<String, SpotifyTrack>()
    private val requests = Semaphore(3)

    // ---- search ----

    suspend fun searchTracks(query: String, locale: Locale = Locale.getDefault()): List<SpotifyTrack> {
        val url = spotifyUrl("searchview/v3/search").newBuilder()
            .addQueryParameter("query", query)
            .addQueryParameter("locale", locale.toLanguageTag())
            .addQueryParameter("entity_types", "track")
            .addQueryParameter("limit", "30")
            .addQueryParameter("page_token", "")
            .addQueryParameter("request_id", UUID.randomUUID().toString())
            .addQueryParameter("timestamp", System.currentTimeMillis().toString())
            .build()
        val response = Proto(authenticated(url, "Spotify search", accept = "application/protobuf"))
        return response.messages(1).mapNotNull { entity ->
            val uri = entity.text(1)?.takeIf { it.startsWith("spotify:track:") } ?: return@mapNotNull null
            val title = entity.text(2)?.takeIf(String::isNotBlank) ?: return@mapNotNull null
            val track = entity.message(5)
            // 3 and 4 are video entries
            if (track?.number(14) in 3..4) return@mapNotNull null
            SpotifyTrack(
                uri = uri,
                title = title,
                artist = track?.messages(4)?.mapNotNull { it.text(2) }?.joinToString(", ").orEmpty(),
                album = null,
                durationMs = ((track?.message(18)?.number(1) ?: 0).coerceIn(0, 2_000_000)) * 1000L,
                imageUrl = spotifyArtwork(entity.text(3)),
            )
        }.distinctBy { it.uri }
    }

    // ---- library ----

    suspend fun playlists(): List<SpotifyPlaylistEntry> {
        val username = session.username()
        val items = mutableListOf<SpotifyPlaylistEntry>()
        var from = 0
        while (true) {
            val url = spotifyUrl("playlist/v2/user").newBuilder().addPathSegment(username).addPathSegment("rootlist")
                .addQueryParameter("decorate", "revision,attributes,length,owner,capabilities,status_code")
                .addQueryParameter("from", from.toString())
                .addQueryParameter("length", "300")
                .build()
            val response = Proto(authenticated(url, "Saved playlists"))
            val contents = response.message(5)
            val rows = contents?.messages(3).orEmpty()
            val info = contents?.messages(4).orEmpty()
            rows.forEachIndexed { index, row ->
                val uri = row.text(1)?.let(::canonicalUri)?.takeIf { it.startsWith("spotify:playlist:") } ?: return@forEachIndexed
                val meta = info.getOrNull(index)
                val status = meta?.number(9)?.let(::unZigZag) ?: 0
                if (status in 400..599) return@forEachIndexed
                val attrs = meta?.message(2)
                items += SpotifyPlaylistEntry(
                    uri = uri,
                    name = attrs?.text(1)?.takeIf(String::isNotBlank) ?: "Playlist",
                    trackCount = meta?.number(3),
                    owner = meta?.text(5),
                    imageUrl = playlistImage(attrs),
                )
            }
            val total = response.number(2) ?: rows.size
            from += rows.size
            if (rows.isEmpty() || !(contents?.number(2) == 1 || from < total)) break
        }
        return items.distinctBy { it.uri }
    }

    /** the account's saved songs, newest first, as bare uris with when each was saved */
    suspend fun savedTrackUris(): List<Pair<String, Long>> {
        val username = session.username()
        val found = linkedMapOf<String, Int>()
        var token = ""
        val seen = mutableSetOf<String>()
        while (true) {
            if (!seen.add(token)) throw SpotifyFailure("Spotify library pagination is stuck.")
            val body = proto {
                writeString(1, username)
                writeString(2, "collection")
                writeString(3, token)
                writeInt32(4, 300)
            }
            val response = Proto(authenticated(spotifyUrl("collection/v2/paging"), "Saved songs", body, "application/vnd.collection-v2.spotify.proto"))
            response.messages(1).forEach { item ->
                val uri = item.text(1)?.let(::canonicalUri) ?: return@forEach
                if (!uri.startsWith("spotify:track:")) return@forEach
                if (item.number(3) == 1) found.remove(uri) else found[uri] = item.number(2) ?: 0
            }
            token = response.text(2).orEmpty()
            if (token.isEmpty()) break
        }
        return found.entries.sortedByDescending { it.value }.map { it.key to it.value * 1000L }
    }

    /** the songs of one playlist, in order, each filled in from the catalogue */
    suspend fun playlistTracks(playlistUri: String): List<SpotifyTrack> {
        val id = canonicalUri(playlistUri)?.substringAfterLast(':') ?: throw SpotifyFailure("Invalid Spotify playlist.")
        val uris = mutableListOf<String>()
        var from = 0
        while (true) {
            val url = spotifyUrl("playlist/v2/playlist/$id").newBuilder()
                .addQueryParameter("from", from.toString())
                .addQueryParameter("length", "300")
                .addQueryParameter("decorate", "revision,attributes,length,owner,capabilities,status_code")
                .build()
            val list = Proto(authenticated(url, "Spotify playlist"))
            val contents = list.message(5)
            val rows = contents?.messages(3).orEmpty()
            rows.forEach { row -> row.text(1)?.let(::canonicalUri)?.takeIf { it.startsWith("spotify:track:") }?.let(uris::add) }
            val total = list.number(2) ?: rows.size
            from += rows.size
            if (rows.isEmpty() || !(contents?.number(2) == 1 || from < total)) break
        }
        return hydrate(uris)
    }

    /** fills in titles, artists, albums and lengths for song uris, keeping their order */
    suspend fun hydrate(uris: List<String>): List<SpotifyTrack> = coroutineScope {
        val valid = uris.mapNotNull(::canonicalUri).filter { it.startsWith("spotify:track:") }
        valid.distinct().filter { !cache.containsKey(it) }.chunked(40).map { chunk ->
            async { requests.withPermit { fetchMetadata(chunk) } }
        }.awaitAll()
        valid.mapNotNull(cache::get)
    }

    private suspend fun fetchMetadata(uris: List<String>) {
        val body = proto {
            uris.forEach { uri ->
                writeByteArray(2, proto {
                    writeString(1, uri)
                    writeByteArray(2, proto { writeEnum(1, 10) })
                })
            }
        }
        val country = Locale.getDefault().country.takeIf { it.length == 2 }
        val url = spotifyUrl("extended-metadata/v0/extended-metadata").newBuilder()
            .addQueryParameter("product", "0")
            .apply { country?.let { addQueryParameter("country", it) } }
            .addQueryParameter("salt", kotlin.random.Random.nextInt().toString())
            .build()
        val response = Proto(authenticated(url, "Spotify metadata", body))
        response.messages(2).forEach { array ->
            val providerStatus = array.message(1)?.number(1) ?: 0
            if (providerStatus != 0 && providerStatus != 200) return@forEach
            array.messages(3).forEach extension@{ data ->
                val status = data.message(1)?.number(1) ?: 0
                if (status != 0 && status != 200) return@extension
                val uri = data.text(2)?.let(::canonicalUri) ?: return@extension
                val value = data.message(3)?.bytes(2) ?: return@extension
                decodeTrack(Proto(value))?.let { cache[uri] = it }
            }
        }
    }

    private suspend fun authenticated(
        url: HttpUrl,
        operation: String,
        body: ByteArray? = null,
        contentType: String = "application/x-protobuf",
        accept: String = contentType,
    ): ByteArray {
        suspend fun send(headers: SpotifySession.Headers): ByteArray {
            val builder = Request.Builder().url(url)
                .header("Authorization", "Bearer ${headers.user}")
                .header("client-token", headers.client)
                .header("Accept", accept)
            if (body != null) builder.post(body.toRequestBody(contentType.toMediaType())) else builder.header("x-accept-list-items", "audio-track")
            return SpotifyTransport.send(builder.build(), operation)
        }
        val headers = session.headers(url.host)
        return try {
            send(headers)
        } catch (failure: SpotifyFailure) {
            if (failure.status != 401) throw failure
            send(session.headers(url.host, rejected = headers))
        }
    }
}

private fun spotifyUrl(path: String): HttpUrl = "https://spclient.wg.spotify.com/".toHttpUrl().newBuilder().addPathSegments(path).build()

private const val BASE62 = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ"

internal fun canonicalUri(value: String): String? {
    val pieces = value.split(':')
    val pair = when {
        pieces.size == 3 && pieces[0] == "spotify" -> pieces[1] to pieces[2]
        pieces.size == 5 && pieces[0] == "spotify" && pieces[1] == "user" && pieces[3] == "playlist" -> "playlist" to pieces[4]
        else -> return null
    }
    if (pair.first !in setOf("track", "album", "artist", "playlist") || pair.second.length !in 21..22 || pair.second.any { it !in BASE62 }) return null
    return "spotify:${pair.first}:${pair.second}"
}

private fun gidUri(kind: String, gid: ByteArray?): String? {
    if (gid == null || gid.size != 16) return null
    var value = BigInteger(1, gid)
    val base = BigInteger.valueOf(62)
    val text = StringBuilder()
    while (value.signum() != 0) {
        val pair = value.divideAndRemainder(base)
        text.append(BASE62[pair[1].toInt()])
        value = pair[0]
    }
    return "spotify:$kind:${text.reverse().toString().padStart(22, '0')}"
}

private fun unZigZag(number: Int): Int = (number ushr 1) xor -(number and 1)

private fun decodeTrack(track: Proto): SpotifyTrack? {
    val uri = gidUri("track", track.bytes(1)) ?: return null
    val title = track.text(2)?.takeIf(String::isNotBlank) ?: return null
    val album = track.message(3)
    val artists = track.messages(4).mapNotNull { it.text(2)?.takeIf(String::isNotBlank) }
    val images = album?.message(17)?.messages(1).orEmpty() + album?.messages(9).orEmpty()
    val isrc = track.messages(10).firstOrNull { it.text(1).equals("isrc", ignoreCase = true) }?.text(2)
    return SpotifyTrack(
        uri = uri,
        title = title,
        artist = artists.joinToString(", "),
        album = album?.text(2)?.takeIf(String::isNotBlank),
        durationMs = track.number(7)?.let(::unZigZag)?.coerceAtLeast(0)?.toLong() ?: 0L,
        imageUrl = images.sortedByDescending { it.number(3)?.let(::unZigZag) ?: 0 }.firstNotNullOfOrNull { image ->
            image.bytes(1)?.takeIf { it.size == 20 }?.let { "https://i.scdn.co/image/${it.joinToString("") { b -> "%02x".format(b.toInt() and 255) }}" }
        },
        isrc = isrc,
    )
}

private val LARGEST_IMAGE = mapOf(
    "ab67616d" to ("0000b273" to setOf("00004851", "00001e02")),
    "ab676161" to ("0000e5eb" to setOf("0000f178", "00005174")),
)

private fun largestImage(url: String?): String? {
    if (url == null) return null
    val match = Regex("^https://i\\.scdn\\.co/image/([0-9a-f]{8})([0-9a-f]{8})([0-9a-f]{24})$").matchEntire(url) ?: return url
    val (family, size, hash) = match.destructured
    val (largest, smaller) = LARGEST_IMAGE[family] ?: return url
    return if (size in smaller) "https://i.scdn.co/image/$family$largest$hash" else url
}

internal fun spotifyArtwork(value: String?): String? {
    if (value == null) return null
    val raw = if (value.matches(Regex("spotify:image:[a-fA-F0-9]{40}"))) "https://i.scdn.co/image/${value.substringAfterLast(':')}" else {
        val url = runCatching { value.toHttpUrl() }.getOrNull() ?: return null
        url.takeIf { it.isHttps && (it.host == "i.scdn.co" || it.host == "mosaic.scdn.co" || it.host.endsWith(".spotifycdn.com")) }?.toString()
    }
    return largestImage(raw)
}

private fun playlistImage(attrs: Proto?): String? {
    attrs ?: return null
    attrs.messages(13).firstNotNullOfOrNull { spotifyArtwork(it.text(2)) }?.let { return it }
    val picture = attrs.bytes(3) ?: return null
    return if (picture.size == 20) "https://i.scdn.co/image/${picture.joinToString("") { "%02x".format(it.toInt() and 255) }}"
    else spotifyArtwork(picture.decodeToString())
}
