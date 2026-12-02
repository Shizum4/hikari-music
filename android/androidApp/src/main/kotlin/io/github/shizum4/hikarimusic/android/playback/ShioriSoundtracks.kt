package io.github.shizum4.hikarimusic.android.playback

import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.media3.session.MediaSession
import androidx.media3.session.SessionCommand
import io.github.shizum4.hikarimusic.shared.db.MusicDatabase
import io.github.shizum4.hikarimusic.shared.model.PlaylistItem
import io.github.shizum4.hikarimusic.shared.model.SearchFilter
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.model.isPodcast
import io.github.shizum4.hikarimusic.shared.model.isNonMusicalVideo
import io.github.shizum4.hikarimusic.shared.settings.BlockedContent
import io.github.shizum4.hikarimusic.shared.state.GlobalYouTubeRepository
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import org.json.JSONObject

internal const val SHIORI_PACKAGE = "moe.shiori.reader"
private const val SHIORI_CERT_SHA256 = "69f11eb9431e43fcebf6f37f685c05ab40b1f71e123fc6968f38af3782695fb9"
internal val shioriSoundtrackCommand = SessionCommand("io.github.shizum4.hikarimusic.shiori.soundtracks", Bundle.EMPTY)

internal fun PackageManager.hasShiori(): Boolean =
    Build.VERSION.SDK_INT >= 28 && hasSigningCertificate(
        SHIORI_PACKAGE,
        SHIORI_CERT_SHA256.chunked(2).map { it.toInt(16).toByte() }.toByteArray(),
        PackageManager.CERT_INPUT_SHA256,
    )

internal fun PackageManager.isShioriController(controller: MediaSession.ControllerInfo): Boolean =
    controller.packageName == SHIORI_PACKAGE &&
        getPackagesForUid(controller.uid)?.contains(SHIORI_PACKAGE) == true && hasShiori()

internal data class ReadingPlaylist(val id: String, val title: String)

internal fun List<SongItem>.readingTracks() = BlockedContent.filterPlayableSongs(this).filterNot { it.isPodcast || it.isNonMusicalVideo }

internal suspend fun readingPlaylists(
    database: MusicDatabase, media: AutomotiveMediaLibrary, title: String, tags: List<String>, recommend: Boolean,
    assigned: List<String>,
): String = coroutineScope {
    val gate = Semaphore(6)
    suspend fun playable(id: String): Boolean {
        try {
            return withTimeoutOrNull(9000) {
                gate.withPermit {
                    withTimeoutOrNull(4500) { media.readingPlaylistSongs(id, 5).readingTracks().isNotEmpty() } == true
                }
            } == true
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            return false
        }
    }
    suspend fun verified(list: List<ReadingPlaylist>): List<ReadingPlaylist> =
        list.distinctBy { it.id }.map { entry -> async { entry.takeIf { playable(it.id) } } }.awaitAll().filterNotNull()
            .distinctBy { it.title.trim().lowercase().replace(Regex("\\s+"), " ") }

    val library = database.dao().playlistsByNameAsc().first()
    val stored = verified(library.filter {
        it.playlist.isLocal || it.playlist.browseId == null
    }.filter { it.songCount > 0 }.map {
        ReadingPlaylist(automotiveStoredPlaylistMediaId(it.playlist), it.title)
    })
    val online = verified(library.filter { !it.playlist.isLocal && it.songCount > 0 }.mapNotNull {
        val id = it.playlist.browseId?.removePrefix("VL") ?: return@mapNotNull null
        ReadingPlaylist(AutomotiveMediaIds.youtubePlaylist(id), it.title)
    })
    val local = (stored + verified(online)).distinctBy { it.title.trim().lowercase().replace(Regex("\\s+"), " ") }
    val name = title.trim().take(120)
    val words = tags.map { it.trim().take(32) }.filter { it.isNotEmpty() }.take(3)
    var selected = emptyList<ReadingPlaylist>()
    if (recommend && name.isNotEmpty()) {
        fun soundtrack(playlist: ReadingPlaylist): Boolean =
            playlist.title.contains(name, ignoreCase = true) &&
                listOf("soundtrack", "ost", "original score").any {
                    Regex("\\b" + it + "\\b", RegexOption.IGNORE_CASE).containsMatchIn(playlist.title)
                }

        suspend fun search(query: String): List<ReadingPlaylist> = try {
            withTimeoutOrNull(3500) {
                GlobalYouTubeRepository.instance.searchFiltered(query, SearchFilter.COMMUNITY_PLAYLIST)
                    .items.filterIsInstance<PlaylistItem>()
                    .map { ReadingPlaylist(AutomotiveMediaIds.youtubePlaylist(it.id.removePrefix("VL")), it.title) }
            }.orEmpty()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            emptyList()
        }

        selected = verified((local.filter(::soundtrack) + search("$name original soundtrack").filter(::soundtrack)).take(6))
        if (selected.isEmpty() && words.isNotEmpty()) {
            val fromLibrary = local.filter { playlist -> words.any { playlist.title.contains(it, ignoreCase = true) } }
            selected = verified((fromLibrary + search(words.joinToString(" ") + " instrumental reading playlist")).take(6))
        }
    }
    fun array(playlists: List<ReadingPlaylist>) = JSONArray().apply {
        playlists.forEach { put(JSONObject().put("id", it.id).put("title", it.title)) }
    }
    val available = assigned.map { id -> async { id.takeIf { playable(it) } } }.awaitAll().filterNotNull()
    JSONObject().put("library", array(local.take(500))).put("recommended", array(selected))
        .put("available", JSONArray(available)).toString()
}
