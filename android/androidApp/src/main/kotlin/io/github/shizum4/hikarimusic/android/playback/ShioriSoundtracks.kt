package io.github.shizum4.hikarimusic.android.playback

import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.media3.session.MediaSession
import androidx.media3.session.SessionCommand
import io.github.shizum4.hikarimusic.shared.db.MusicDatabase
import io.github.shizum4.hikarimusic.shared.model.PlaylistItem
import io.github.shizum4.hikarimusic.shared.model.SearchFilter
import io.github.shizum4.hikarimusic.shared.state.GlobalYouTubeRepository
import kotlinx.coroutines.CancellationException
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

internal suspend fun readingPlaylists(database: MusicDatabase, title: String, tags: List<String>, recommend: Boolean): String {
    val local = database.dao().playlistsByNameAsc().first().map {
        ReadingPlaylist(automotiveStoredPlaylistMediaId(it.playlist), it.title)
    }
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
            withTimeoutOrNull(7000) {
                GlobalYouTubeRepository.instance.searchFiltered(query, SearchFilter.COMMUNITY_PLAYLIST)
                    .items.filterIsInstance<PlaylistItem>()
                    .map { ReadingPlaylist(AutomotiveMediaIds.youtubePlaylist(it.id), it.title) }
            }.orEmpty()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            emptyList()
        }

        selected = (local.filter(::soundtrack) + search("$name original soundtrack").filter(::soundtrack)).distinctBy { it.id }
        if (selected.isEmpty() && words.isNotEmpty()) {
            val fromLibrary = local.filter { playlist -> words.any { playlist.title.contains(it, ignoreCase = true) } }
            selected = (fromLibrary + search(words.joinToString(" ") + " instrumental reading playlist")).distinctBy { it.id }
        }
    }
    fun array(playlists: List<ReadingPlaylist>) = JSONArray().apply {
        playlists.forEach { put(JSONObject().put("id", it.id).put("title", it.title)) }
    }
    return JSONObject().put("library", array(local.take(500))).put("recommended", array(selected.take(10))).toString()
}
