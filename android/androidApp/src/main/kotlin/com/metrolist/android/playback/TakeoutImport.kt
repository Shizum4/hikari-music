/**
 * Hikari Music, GPL-3.0
 */

package com.metrolist.android.playback

import android.content.Context
import android.net.Uri
import com.metrolist.shared.db.MusicDatabase
import com.metrolist.shared.db.entities.Event
import com.metrolist.shared.db.upsertHistorySong
import com.metrolist.shared.model.ArtistTiny
import com.metrolist.shared.model.SongItem
import com.metrolist.shared.playlistimport.ImportSourceType
import com.metrolist.shared.playlistimport.PlaylistImportManager
import com.metrolist.shared.playlistimport.PlaylistImportManager.CsvTrack
import com.metrolist.shared.state.GlobalYouTubeRepository
import com.metrolist.shared.state.SongLikeState
import com.metrolist.shared.storage.LibraryHolds
import com.metrolist.shared.takeout.Takeout
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.datetime.TimeZone
import kotlinx.datetime.toLocalDateTime
import java.util.zip.ZipInputStream
import kotlin.time.Instant

/**
 * Settings > Backup & import > YouTube Music Takeout: reads a Takeout zip and puts its library
 * songs in as likes, its playlists as own playlists and its YouTube Music plays in history.
 * Likes and playlist songs download, as any like does.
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
            SongLikeState.addLikes(liked)

            for (playlist in data.playlists) {
                val tracks = playlist.ids.map { CsvTrack(title = "", artist = "", videoId = it) }
                val matches = manager.resolveImportTracks(tracks, null, ImportSourceType.YOUTUBE)
                if (matches.isEmpty()) continue
                manager.importResolvedTracks(playlist.title, matches, PlaylistImportManager.Destination.NewLocal, null)
                LibraryHolds.want(matches.map { it.second })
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
