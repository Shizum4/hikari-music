/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.shared.auth

import io.github.shizum4.hikarimusic.shared.db.MusicDatabase
import io.github.shizum4.hikarimusic.shared.db.syncRemoteLibraryItems
import io.github.shizum4.hikarimusic.shared.model.AlbumItem
import io.github.shizum4.hikarimusic.shared.model.ArtistItem
import io.github.shizum4.hikarimusic.shared.model.PlaylistItem
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.playlistimport.ImportSourceType
import io.github.shizum4.hikarimusic.shared.playlistimport.PlaylistImportManager
import io.github.shizum4.hikarimusic.shared.playlistimport.PlaylistImportManager.CsvTrack
import io.github.shizum4.hikarimusic.shared.settings.Settings
import io.github.shizum4.hikarimusic.shared.settings.YouTubeAccountMode
import io.github.shizum4.hikarimusic.shared.state.GlobalYouTubeRepository
import io.github.shizum4.hikarimusic.shared.state.SongLikeState
import io.github.shizum4.hikarimusic.shared.state.loadLikedSongPages
import kotlinx.coroutines.flow.first
import kotlinx.datetime.TimeZone
import kotlinx.datetime.toLocalDateTime
import kotlin.time.Clock

/**
 * Reads a YouTube Music account into the local Library once: likes, playlists with their songs,
 * saved albums and subscribed artists. Everything merges with what is already there (same video,
 * playlist name, album or artist id is not added twice) and nothing downloads or goes back to
 * Google. In IMPORT mode the account is forgotten afterwards.
 */
class YouTubeAccountImport(
    private val database: MusicDatabase,
) {
    data class Result(
        val likes: Int,
        val playlists: Int,
        val albums: Int,
        val artists: Int,
    )

    suspend fun run(): Result {
        check(Settings.shared.hasYouTubeAccount) { "Sign in to YouTube Music first" }
        val settings = Settings.shared
        settings.youTubeImportRunning = true
        AuthManager().restorePersistedSession()
        try {
            val repository = GlobalYouTubeRepository.instance
            val liked = loadLikedSongPages(repository.getPlaylistPages("VLLM", applyContentFilters = false)) {}.orEmpty()
            val newLikes = SongLikeState.addLikes(liked.asReversed(), download = false)

            val library = repository.getCompleteLibraryItemsResult(force = true).items
            val albums = library.filterIsInstance<AlbumItem>()
            val artists = library.filterIsInstance<ArtistItem>()
            database.syncRemoteLibraryItems(albums + artists, Clock.System.now().toLocalDateTime(TimeZone.UTC))

            val manager = PlaylistImportManager(database, repository)
            var playlists = 0
            for (playlist in library.filterIsInstance<PlaylistItem>().filter { it.id.removePrefix("VL") !in SKIPPED_PLAYLISTS }) {
                val songs = loadLikedSongPages(repository.getPlaylistPages(playlist.id, applyContentFilters = false)) {}.orEmpty()
                if (songs.isEmpty()) continue
                val existing = database.dao().allPlaylists().first().firstOrNull { it.name.equals(playlist.title, ignoreCase = true) }
                val present = existing?.let { database.dao().playlistSongMaps(it.id, 0).mapTo(mutableSetOf()) { map -> map.songId } }.orEmpty()
                val fresh = songs.filter { it.id !in present }.distinctBy(SongItem::id)
                if (fresh.isEmpty()) continue
                val matches = fresh.map { CsvTrack(title = it.title, artist = "", videoId = it.id) to it }
                val destination = existing?.let { PlaylistImportManager.Destination.EXISTING(it) } ?: PlaylistImportManager.Destination.NewLocal
                manager.importResolvedTracks(playlist.title, matches, destination, ImportSourceType.YOUTUBE, coverUrl = playlist.thumbnail)
                playlists++
            }
            return Result(newLikes, playlists, albums.size, artists.size)
        } finally {
            settings.youTubeImportRunning = false
            if (settings.youTubeAccountMode == YouTubeAccountMode.IMPORT) forget()
            AuthManager().restorePersistedSession()
        }
    }

    companion object {
        /** Liked music is imported as likes; "Episodes for later" is not music. */
        private val SKIPPED_PLAYLISTS = setOf("LM", "SE")

        /** Drops the stored cookie and account ids; local likes and playlists stay as they are. */
        suspend fun forget() {
            AuthManager().clearAllCredentials()
            Settings.shared.innerTubeCookie = ""
        }
    }
}
