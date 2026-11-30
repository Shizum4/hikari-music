/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.android.playback

import android.content.Context
import android.net.Uri
import io.github.shizum4.hikarimusic.shared.db.MusicDatabase
import io.github.shizum4.hikarimusic.shared.db.entities.Event
import io.github.shizum4.hikarimusic.shared.db.upsertHistorySong
import io.github.shizum4.hikarimusic.shared.model.ArtistTiny
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.playlistimport.ImportSourceType
import io.github.shizum4.hikarimusic.shared.playlistimport.PlaylistImportManager
import io.github.shizum4.hikarimusic.shared.playlistimport.PlaylistImportManager.CsvTrack
import io.github.shizum4.hikarimusic.shared.state.GlobalYouTubeRepository
import io.github.shizum4.hikarimusic.shared.state.SongLikeState
import io.github.shizum4.hikarimusic.shared.takeout.Takeout
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.datetime.TimeZone
import kotlinx.datetime.toLocalDateTime
import java.util.zip.ZipInputStream
import kotlin.time.Instant

/**
 * Settings > Backup & import > YouTube Music Takeout: reads a Takeout zip and puts its library
 * songs in as likes, its playlists as own playlists and its YouTube Music plays in history.
 * Nothing downloads: the library is metadata, and only an explicit download fetches files.
 */
class TakeoutImport(
    private val context: Context,
    private val database: MusicDatabase,
) {
    data class Result(
        val likes: Int,
        val playlists: Int,
        val plays: Int,
    )

    suspend fun run(zip: Uri): Result =
        withContext(Dispatchers.IO) {
            val data = Takeout.parse(read(zip))
            check(data.likes.isNotEmpty() || data.playlists.isNotEmpty() || data.plays.isNotEmpty()) { "No YouTube Music data in this file" }
            val manager = PlaylistImportManager(database, GlobalYouTubeRepository.instance)

            val liked = manager.resolveImportTracks(data.likes.map(::csvTrack), null, ImportSourceType.YOUTUBE).map { it.second }
            SongLikeState.addLikes(liked, download = false)

            for (playlist in data.playlists) {
                val tracks = playlist.ids.map { CsvTrack(title = "", artist = "", videoId = it) }
                val matches = manager.resolveImportTracks(tracks, null, ImportSourceType.YOUTUBE)
                if (matches.isEmpty()) continue
                manager.importResolvedTracks(playlist.title, matches, PlaylistImportManager.Destination.NewLocal, null)
            }

            val dao = database.dao()
            for (play in data.plays) {
                val song =
                    SongItem(
                        id = play.song.id,
                        title = play.song.title,
                        thumbnail = null,
                        artists = play.song.artist.takeIf(String::isNotBlank)?.let { listOf(ArtistTiny(null, it)) }.orEmpty(),
                        album = null,
                    )
                dao.upsertHistorySong(song)
                dao.insert(
                    Event(
                        songId = song.id,
                        timestamp = Instant.fromEpochMilliseconds(play.at).toLocalDateTime(TimeZone.UTC),
                        playTime = 0,
                        playTimeKnown = false,
                        source = "TAKEOUT",
                        // Unique per play, so importing the same Takeout twice adds nothing.
                        remoteFeedbackToken = "takeout:${play.song.id}:${play.at}",
                    ),
                )
            }
            Result(liked.size, data.playlists.size, data.plays.size)
        }

    /** The Takeout's CSV, HTML and JSON files by path (photos and videos are skipped). */
    private fun read(zip: Uri): Map<String, String> {
        val files = mutableMapOf<String, String>()
        val input = checkNotNull(context.contentResolver.openInputStream(zip)) { "Cannot open the file" }
        ZipInputStream(input.buffered()).use { stream ->
            while (true) {
                val entry = stream.nextEntry ?: break
                val name = entry.name
                if (!entry.isDirectory && name.substringAfterLast('.').lowercase() in setOf("csv", "html", "json")) {
                    val bytes = stream.readBytes()
                    check(bytes.size <= MAX_FILE) { "$name is too large" }
                    files[name] = bytes.decodeToString()
                }
            }
        }
        return files
    }

    private fun csvTrack(song: Takeout.Song) = CsvTrack(title = song.title, artist = song.artist, videoId = song.id, album = song.album)

    private companion object {
        const val MAX_FILE = 64 * 1024 * 1024
    }
}
