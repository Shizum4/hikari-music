package io.github.shizum4.hikarimusic.android.links

import io.github.shizum4.hikarimusic.android.ui.IncomingDestination
import io.github.shizum4.hikarimusic.shared.model.AlbumItem
import io.github.shizum4.hikarimusic.shared.model.PlaylistItem
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.model.YTItem
import java.util.Locale
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import org.jsoup.Jsoup

internal object SpotifyLinks {
    private const val MAX_PAGE_BYTES = 1024 * 1024L
    private val idPattern = Regex("[A-Za-z0-9]{22}")
    private val separators = Regex("[^\\p{L}\\p{N}]+")
    private val client =
        OkHttpClient.Builder()
            .followRedirects(false)
            .followSslRedirects(false)
            .callTimeout(8, TimeUnit.SECONDS)
            .build()

    enum class Kind { TRACK, ALBUM, PLAYLIST }

    data class Metadata(val kind: Kind, val title: String, val artist: String?) {
        val query: String get() = listOfNotNull(title, artist).joinToString(" ")
    }

    private fun spotifyUrl(raw: String): HttpUrl? {
        val candidate = if (raw.startsWith("spotify:")) {
            val item = raw.removePrefix("spotify:").split(':')
            if (item.size != 2 || !idPattern.matches(item[1])) return null
            "https://open.spotify.com/${item[0]}/${item[1]}"
        } else {
            raw
        }
        return candidate.toHttpUrlOrNull()?.takeIf(::isSpotify)
    }

    fun parseLink(raw: String): HttpUrl? {
        val url = spotifyUrl(raw) ?: return null
        if (url.host == "spotify.link") return url.newBuilder().fragment(null).build()
        if (kind(url) == null) return null
        return url.newBuilder().query(null).fragment(null).build()
    }

    private fun isSpotify(url: HttpUrl): Boolean =
        url.isHttps &&
            url.port == 443 &&
            url.username.isEmpty() &&
            url.password.isEmpty() &&
            (url.host == "spotify.link" || url.host == "open.spotify.com")

    private fun kind(url: HttpUrl): Kind? {
        val parts = itemPath(url) ?: return null
        return when (parts[0]) {
            "track" -> Kind.TRACK
            "album" -> Kind.ALBUM
            "playlist" -> Kind.PLAYLIST
            else -> null
        }
    }

    private fun itemPath(url: HttpUrl): List<String>? {
        if (url.host != "open.spotify.com") return null
        val parts = url.pathSegments.dropWhile { it.startsWith("intl-") }.dropLastWhile { it.isEmpty() }
        return parts.takeIf { it.size == 2 && idPattern.matches(it[1]) }
    }

    suspend fun libraryUri(raw: String): String? = spotifyUrl(raw.trim())?.let { resolveUri(it, includeArtist = true) }

    suspend fun playbackUri(start: HttpUrl): String? = resolveUri(start, includeArtist = false)

    private suspend fun resolveUri(
        start: HttpUrl,
        includeArtist: Boolean,
    ): String? =
        withContext(Dispatchers.IO) {
            var url = start
            repeat(5) {
                if (!isSpotify(url)) return@withContext null
                if (includeArtist) {
                    val parts = itemPath(url)
                    if (parts?.first() == "artist") return@withContext "spotify:artist:${parts[1]}"
                }
                val kind = kind(url)
                if (kind != null) {
                    val id = url.pathSegments.dropLastWhile { it.isEmpty() }.last()
                    return@withContext "spotify:${kind.name.lowercase(Locale.ROOT)}:$id"
                }
                if (url.host != "spotify.link") return@withContext null
                client.newCall(Request.Builder().url(url).build()).execute().use { response ->
                    if (!response.isRedirect) return@withContext null
                    url = response.header("Location")?.let(url::resolve) ?: return@withContext null
                }
            }
            null
        }

    suspend fun metadata(start: HttpUrl): Metadata? =
        withContext(Dispatchers.IO) {
            var url = start
            repeat(5) {
                if (!isSpotify(url)) return@withContext null
                client.newCall(Request.Builder().url(url).build()).execute().use { response ->
                    if (response.isRedirect) {
                        url = response.header("Location")?.let(url::resolve) ?: return@withContext null
                    } else {
                        val kind = kind(url) ?: return@withContext null
                        if (!response.isSuccessful) return@withContext null
                        return@withContext extract(kind, response.peekBody(MAX_PAGE_BYTES).string())
                    }
                }
            }
            null
        }

    fun extract(kind: Kind, html: String): Metadata? {
        val document = Jsoup.parse(html)
        fun property(key: String): String? =
            document.head().selectFirst("meta[property=$key]")?.attr("content")?.trim()?.takeIf { it.isNotEmpty() }

        val ogTitle = property("og:title") ?: return null
        val title =
            if (kind == Kind.ALBUM && ogTitle.startsWith("Listen to ") && ogTitle.contains(" - Album by ")) {
                ogTitle.removePrefix("Listen to ").substringBeforeLast(" - Album by ").trim()
            } else {
                ogTitle
            }
        if (title.isEmpty()) return null
        val artist =
            if (kind == Kind.PLAYLIST) {
                null
            } else {
                property("og:description")?.substringBefore(" · ", "")?.trim()?.takeIf { it.isNotEmpty() }
            }
        return Metadata(kind, title, artist)
    }

    fun match(metadata: Metadata, items: List<YTItem>): IncomingDestination? {
        val title = normalize(metadata.title)
        val creator = metadata.artist?.let(::normalize)?.takeIf { it.isNotEmpty() }
        return when (metadata.kind) {
            Kind.TRACK -> {
                items.filterIsInstance<SongItem>().firstOrNull {
                    normalize(it.title) == title && creator != null && it.artists.any { artist -> normalize(artist.name) == creator }
                }?.let { IncomingDestination.PlayVideo(it.id, null) }
            }
            Kind.ALBUM -> {
                items.filterIsInstance<AlbumItem>().firstOrNull {
                    normalize(it.title) == title && creator != null && it.artists.any { artist -> normalize(artist.name) == creator }
                }?.let { IncomingDestination.Album(it.id) }
            }
            Kind.PLAYLIST -> {
                items.filterIsInstance<PlaylistItem>()
                    .filter { normalize(it.title) == title }
                    .distinctBy { it.id }
                    .singleOrNull()
                    ?.let { IncomingDestination.Playlist(it.id) }
            }
        }
    }

    private fun normalize(value: String): String =
        value.lowercase(Locale.ROOT).replace(separators, " ").trim()
}
