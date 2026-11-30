/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.shared.profiles

import io.github.shizum4.hikarimusic.shared.db.MusicDatabase
import io.github.shizum4.hikarimusic.shared.db.daos.LibraryMark
import io.github.shizum4.hikarimusic.shared.db.entities.Event
import io.github.shizum4.hikarimusic.shared.db.entities.HistoryProvenance
import io.github.shizum4.hikarimusic.shared.db.entities.HistorySnapshot
import io.github.shizum4.hikarimusic.shared.db.entities.HikariMeta
import io.github.shizum4.hikarimusic.shared.db.entities.HikariProfileStash
import io.github.shizum4.hikarimusic.shared.db.entities.PlayCountEntity
import io.github.shizum4.hikarimusic.shared.db.entities.PlaylistEntity
import io.github.shizum4.hikarimusic.shared.db.entities.PlaylistSongMap
import io.github.shizum4.hikarimusic.shared.db.withDatabaseTransaction
import io.github.shizum4.hikarimusic.shared.settings.Settings
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** The profile's settings that live in [Settings]: its likes (SongLikeState's store), dislikes, kept playlists, unlike action. */
@Serializable
data class ProfileSettings(
    val likedSongsJson: String = "[]",
    val likedSongsRecencyJson: String = "[]",
    val likedSongIds: String = "",
    val likedSongsCustomOrdersJson: String = "{}",
    val likedSongsOrderCustomized: Boolean = false,
    val dislikedSongIds: String = "",
    val keepDownloadedPlaylistsJson: String = "",
    val unlikeAction: String = "delete",
) {
    fun apply(settings: Settings = Settings.shared) {
        settings.likedSongsJson = likedSongsJson
        settings.likedSongsRecencyJson = likedSongsRecencyJson
        settings.likedSongIds = likedSongIds
        settings.likedSongsCustomOrdersJson = likedSongsCustomOrdersJson
        settings.likedSongsOrderCustomized = likedSongsOrderCustomized
        settings.dislikedSongIds = dislikedSongIds
        settings.keepDownloadedPlaylistsJson = keepDownloadedPlaylistsJson
        settings.hikariUnlikeAction = unlikeAction
    }

    companion object {
        fun read(settings: Settings = Settings.shared) =
            ProfileSettings(
                likedSongsJson = settings.likedSongsJson,
                likedSongsRecencyJson = settings.likedSongsRecencyJson,
                likedSongIds = settings.likedSongIds,
                likedSongsCustomOrdersJson = settings.likedSongsCustomOrdersJson,
                likedSongsOrderCustomized = settings.likedSongsOrderCustomized,
                dislikedSongIds = settings.dislikedSongIds,
                keepDownloadedPlaylistsJson = settings.keepDownloadedPlaylistsJson,
                unlikeAction = settings.hikariUnlikeAction,
            )
    }
}

/**
 * A profile's whole library while it is not the active one. Field names follow protocol/schema/profile-doc.json
 * (likes, playlists, history) so the Phase 3 sync maps it without guessing.
 */
@Serializable
data class ProfileStash(
    val settings: ProfileSettings = ProfileSettings(),
    val playlists: List<PlaylistEntity> = emptyList(),
    val playlistSongs: List<PlaylistSongMap> = emptyList(),
    val history: List<Event> = emptyList(),
    val historySnapshots: List<HistorySnapshot> = emptyList(),
    val historyProvenance: List<HistoryProvenance> = emptyList(),
    val playCounts: List<PlayCountEntity> = emptyList(),
    val likedAlbums: List<LibraryMark> = emptyList(),
    val likedArtists: List<LibraryMark> = emptyList(),
    val songMarks: List<LibraryMark> = emptyList(),
)

/**
 * Per-profile library by swapping: Metrolist's tables always hold only the active profile's likes, playlists and
 * history (so none of its queries need a profile filter); every other profile waits in `hikari_profile_stash`.
 * Shared rows (songs, albums, artists, lyrics, files) are never deleted, only their per-profile flags move.
 */
object ProfileLibrary {
    const val OWNER_KEY = "owner"

    // Settings are not part of the DB transaction: the incoming profile's settings wait here until applied.
    const val PENDING_SETTINGS_KEY = "pendingSettings"
    private val json = Json { ignoreUnknownKeys = true }

    suspend fun owner(database: MusicDatabase): String? = database.dao().meta(OWNER_KEY)

    /** First run: the live tables already belong to whoever is current. */
    suspend fun claim(
        database: MusicDatabase,
        profileId: String,
    ) = database.dao().upsertMeta(HikariMeta(OWNER_KEY, profileId))

    /**
     * Moves the live library of [from] (with [fromSettings]) into the stash and [to]'s stash into the live tables, in
     * one transaction. The caller then applies [pendingSettings] and clears them with [settingsApplied].
     */
    suspend fun swap(
        database: MusicDatabase,
        from: String,
        to: String,
        fromSettings: ProfileSettings,
    ) {
        val dao = database.dao()
        database.withDatabaseTransaction {
            check(dao.meta(OWNER_KEY) == from) { "live library is not $from's" }
            val playlists = dao.ownedPlaylists()
            val playlistIds = playlists.map(PlaylistEntity::id)
            val outgoing =
                ProfileStash(
                    settings = fromSettings,
                    playlists = playlists,
                    playlistSongs = playlistIds.chunked(CHUNK).flatMap { dao.playlistMapsOf(it) },
                    history = dao.allEvents(),
                    historySnapshots = dao.allHistorySnapshots(),
                    historyProvenance = dao.allHistoryProvenance(),
                    playCounts = dao.allPlayCounts(),
                    likedAlbums = dao.albumMarks(),
                    likedArtists = dao.artistMarks(),
                    songMarks = dao.songMarks(),
                )
            playlistIds.chunked(CHUNK).forEach { dao.deletePlaylists(it) }
            dao.clearHistoryProvenance()
            dao.deleteAllEvents()
            dao.deleteAllPlayCounts()
            dao.clearAlbumMarks()
            dao.clearArtistMarks()
            dao.clearSongMarks()

            val incoming = dao.stash(to)?.let { json.decodeFromString<ProfileStash>(it.json) } ?: ProfileStash()
            val incomingPlaylistIds = incoming.playlists.map(PlaylistEntity::id)
            // A remote playlist the other profile only cached is replaced by this profile's saved copy.
            incomingPlaylistIds.chunked(CHUNK).forEach { dao.deletePlaylists(it) }
            dao.insertPlaylistEntities(incoming.playlists)
            // Events and playlist rows reference song rows; never restore one whose song is gone.
            val songIds =
                (incoming.playlistSongs.map(PlaylistSongMap::songId) + incoming.history.map(Event::songId))
                    .distinct()
                    .chunked(CHUNK)
                    .flatMapTo(hashSetOf()) { dao.existingSongIds(it) }
            dao.insertPlaylistMaps(incoming.playlistSongs.filter { it.songId in songIds })
            val events = incoming.history.filter { it.songId in songIds }
            val restoredEventIds = events.mapTo(hashSetOf()) { it.id }
            dao.insertEvents(events)
            dao.insertHistorySnapshots(incoming.historySnapshots.filter { it.eventId in restoredEventIds })
            dao.insertHistoryProvenance(incoming.historyProvenance.map {
                if (it.eventId != null && it.eventId !in restoredEventIds) it.copy(eventId = null) else it
            })
            dao.insertPlayCounts(incoming.playCounts)
            incoming.likedAlbums.forEach { dao.restoreAlbumMark(it.id, it.bookmarkedAt, it.likedDate, it.inLibrary) }
            incoming.likedArtists.forEach { dao.restoreArtistMark(it.id, it.bookmarkedAt) }
            incoming.songMarks.forEach { dao.restoreSongMark(it.id, it.liked, it.likedDate, it.inLibrary) }

            dao.deleteStash(to)
            dao.upsertStash(HikariProfileStash(from, json.encodeToString(outgoing)))
            dao.upsertMeta(HikariMeta(PENDING_SETTINGS_KEY, json.encodeToString(incoming.settings)))
            dao.upsertMeta(HikariMeta(OWNER_KEY, to))
        }
    }

    suspend fun pendingSettings(database: MusicDatabase): ProfileSettings? =
        database.dao().meta(PENDING_SETTINGS_KEY)?.let { json.decodeFromString<ProfileSettings>(it) }

    suspend fun settingsApplied(database: MusicDatabase) = database.dao().deleteMeta(PENDING_SETTINGS_KEY)

    private const val CHUNK = 500
}
