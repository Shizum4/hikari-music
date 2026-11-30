/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.shared.db.daos

import androidx.room3.Dao
import androidx.room3.Insert
import androidx.room3.OnConflictStrategy
import androidx.room3.Query
import androidx.room3.Transaction
import androidx.room3.Upsert
import io.github.shizum4.hikarimusic.shared.db.entities.Album
import io.github.shizum4.hikarimusic.shared.db.entities.Event
import io.github.shizum4.hikarimusic.shared.db.entities.HistoryProvenance
import io.github.shizum4.hikarimusic.shared.db.entities.HistorySnapshot
import io.github.shizum4.hikarimusic.shared.db.entities.HikariDownload
import io.github.shizum4.hikarimusic.shared.db.entities.HikariMeta
import io.github.shizum4.hikarimusic.shared.db.entities.HikariProfileStash
import io.github.shizum4.hikarimusic.shared.db.entities.PlayCountEntity
import io.github.shizum4.hikarimusic.shared.db.entities.PlaylistEntity
import io.github.shizum4.hikarimusic.shared.db.entities.PlaylistSongMap
import io.github.shizum4.hikarimusic.shared.db.entities.Song
import kotlinx.coroutines.flow.Flow
import kotlinx.datetime.LocalDateTime
import kotlinx.serialization.Serializable

/** Like/bookmark/library flags of one shared album, artist or song row, which belong to the active profile. */
@Serializable
data class LibraryMark(
    val id: String,
    val bookmarkedAt: LocalDateTime? = null,
    val likedDate: LocalDateTime? = null,
    val inLibrary: LocalDateTime? = null,
    val liked: Boolean = false,
)

// Built-in auto playlists are views over other data, never a profile's own playlist.
private const val OWNED_PLAYLISTS =
    "id NOT IN ('LP_LIKED', 'LP_DOWNLOADED', 'LP_WEEKLY_MOST', 'LP_MONTHLY_MOST') AND (isLocal OR browseId IS NULL OR bookmarkedAt IS NOT NULL)"

/** Queries for Hikari Music's per-profile library: virtual entries plus the downloads a profile holds. */
data class HikariPlaylistPreview(
    @androidx.room3.Embedded val playlist: PlaylistEntity,
    val songCount: Int,
    val previewThumbnail: String?,
)

@Dao
interface HikariDao {
    /** 0-based position of [songId] in [albumId], the source of the file name's track number. */
    @Query("SELECT `index` FROM song_album_map WHERE songId = :songId AND albumId = :albumId LIMIT 1")
    suspend fun albumTrackIndex(
        songId: String,
        albumId: String,
    ): Int?

    // Download holders

    @Upsert
    suspend fun upsertHikariDownloads(downloads: List<HikariDownload>)

    @Query("INSERT OR IGNORE INTO hikari_download (profileId, songId, at, deleted) VALUES (:profileId, :songId, :at, 0)")
    suspend fun insertHold(
        profileId: String,
        songId: String,
        at: Long,
    )

    @Query("UPDATE hikari_download SET deleted = 0, at = :at WHERE profileId = :profileId AND songId = :songId AND deleted = 1")
    suspend fun reviveHold(
        profileId: String,
        songId: String,
        at: Long,
    )

    /** The profile wants [songId] on disk; a live row keeps its original time so Library order stays put. */
    @Transaction
    suspend fun hold(
        profileId: String,
        songIds: List<String>,
        at: Long,
    ) = songIds.forEach {
        insertHold(profileId, it, at)
        reviveHold(profileId, it, at)
    }

    @Query("SELECT songId FROM hikari_download WHERE profileId = :profileId AND deleted = 0")
    suspend fun heldSongIds(profileId: String): List<String>

    @Query("SELECT COUNT(*) FROM hikari_download WHERE songId = :songId AND deleted = 0")
    suspend fun liveHolderCount(songId: String): Int

    @Query("SELECT COUNT(*) FROM hikari_download WHERE profileId = :profileId AND songId = :songId AND deleted = 0")
    suspend fun isHeldBy(
        profileId: String,
        songId: String,
    ): Boolean

    @Query("UPDATE hikari_download SET deleted = 1, at = :at WHERE profileId = :profileId AND songId = :songId AND deleted = 0")
    suspend fun tombstoneDownload(
        profileId: String,
        songId: String,
        at: Long,
    )

    @Query("SELECT COUNT(*) FROM hikari_download")
    suspend fun hikariDownloadRowCount(): Int

    @Query("SELECT songId FROM cached_audio WHERE kind = 'DOWNLOAD'")
    suspend fun downloadedSongIds(): List<String>

    @Query("SELECT h.songId FROM hikari_download h JOIN cached_audio c ON c.songId = h.songId AND c.kind = 'DOWNLOAD' WHERE h.profileId = :profileId AND h.deleted = 0")
    fun hikariDownloadedIds(profileId: String): Flow<List<String>>

    /**
     * The active profile's Library songs: its likes and library songs, which stay virtual, and
     * the downloads it holds. Newest first by download, like or library time.
     */
    @Transaction
    @Query(
        "SELECT song.* FROM song LEFT JOIN hikari_download h ON h.songId = song.id " +
            "AND h.profileId = :profileId AND h.deleted = 0 " +
            "WHERE song.liked OR song.inLibrary IS NOT NULL OR h.songId IS NOT NULL " +
            "ORDER BY MAX(COALESCE(h.at, 0), COALESCE(song.likedDate, 0), COALESCE(song.inLibrary, 0)) DESC",
    )
    fun hikariLibrarySongs(profileId: String): Flow<List<Song>>

    /** The active profile's saved albums (bookmarks belong to the active profile), newest first, files or not. */
    @Transaction
    @Query("SELECT * FROM album WHERE bookmarkedAt IS NOT NULL ORDER BY bookmarkedAt DESC")
    fun hikariSavedAlbums(): Flow<List<Album>>

    @Query(
        // own and followed playlists are listed with or without files: the Library is virtual
        "SELECT p.*, CASE WHEN p.isLocal OR p.browseId IS NULL THEN (SELECT COUNT(*) FROM playlist_song_map WHERE playlistId = p.id) " +
            "ELSE COALESCE(NULLIF(p.remoteSongCount, 0), (SELECT COUNT(*) FROM playlist_song_map WHERE playlistId = p.id)) END AS songCount, " +
            "(SELECT s.thumbnailUrl FROM playlist_song_map pm JOIN song s ON s.id = pm.songId " +
            "WHERE pm.playlistId = p.id AND s.thumbnailUrl IS NOT NULL AND s.thumbnailUrl != '' " +
            "ORDER BY pm.position, pm.id LIMIT 1) AS previewThumbnail " +
            "FROM playlist p WHERE $OWNED_PLAYLISTS " +
            "AND EXISTS(SELECT 1 FROM hikari_meta WHERE `key` = 'owner' AND value = :profileId)",
    )
    fun hikariLibraryPlaylists(profileId: String): Flow<List<HikariPlaylistPreview>>

    /** True while one of the active profile's playlists or liked albums still contains the song. */
    @Query(
        "SELECT EXISTS(SELECT 1 FROM playlist_song_map m JOIN playlist p ON p.id = m.playlistId WHERE m.songId = :songId " +
            "AND p.id NOT IN ('LP_LIKED', 'LP_DOWNLOADED', 'LP_WEEKLY_MOST', 'LP_MONTHLY_MOST') " +
            "AND (p.isLocal OR p.browseId IS NULL OR p.bookmarkedAt IS NOT NULL)) " +
            "OR EXISTS(SELECT 1 FROM song_album_map sa JOIN album a ON a.id = sa.albumId WHERE sa.songId = :songId AND a.bookmarkedAt IS NOT NULL) " +
            "OR EXISTS(SELECT 1 FROM song s JOIN album a ON a.id = s.albumId WHERE s.id = :songId AND a.bookmarkedAt IS NOT NULL)",
    )
    suspend fun heldByActiveCollections(songId: String): Boolean

    @Query("SELECT songId FROM playlist_song_map WHERE playlistId = :playlistId")
    suspend fun playlistSongIds(playlistId: String): List<String>

    @Query("SELECT songId FROM song_album_map WHERE albumId = :albumId")
    suspend fun albumSongIds(albumId: String): List<String>

    // Stash and swap state

    @Upsert
    suspend fun upsertStash(stash: HikariProfileStash)

    @Query("SELECT * FROM hikari_profile_stash WHERE profileId = :profileId")
    suspend fun stash(profileId: String): HikariProfileStash?

    @Query("DELETE FROM hikari_profile_stash WHERE profileId = :profileId")
    suspend fun deleteStash(profileId: String)

    @Upsert
    suspend fun upsertMeta(meta: HikariMeta)

    @Query("SELECT value FROM hikari_meta WHERE `key` = :key")
    suspend fun meta(key: String): String?

    // Hub sync (androidApp sync/HubSync.kt)

    @Query("SELECT * FROM hikari_download WHERE profileId = :profileId")
    suspend fun hikariDownloadsOf(profileId: String): List<HikariDownload>

    @Query("SELECT * FROM event ORDER BY timestamp DESC, id DESC LIMIT :limit")
    suspend fun recentEvents(limit: Int): List<Event>

    @Query("DELETE FROM hikari_meta WHERE `key` = :key")
    suspend fun deleteMeta(key: String)

    // Capture the active profile

    @Query("SELECT * FROM playlist WHERE $OWNED_PLAYLISTS")
    suspend fun ownedPlaylists(): List<PlaylistEntity>

    @Query("SELECT * FROM playlist_song_map WHERE playlistId IN (:playlistIds)")
    suspend fun playlistMapsOf(playlistIds: List<String>): List<PlaylistSongMap>

    @Query("SELECT * FROM event")
    suspend fun allEvents(): List<Event>

    @Query("SELECT * FROM history_snapshot")
    suspend fun allHistorySnapshots(): List<HistorySnapshot>

    @Query("SELECT * FROM history_provenance")
    suspend fun allHistoryProvenance(): List<HistoryProvenance>

    @Query("DELETE FROM history_provenance")
    suspend fun clearHistoryProvenance()

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun insertHistorySnapshots(snapshots: List<HistorySnapshot>)

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun insertHistoryProvenance(provenance: List<HistoryProvenance>)

    @Query("SELECT * FROM playCount")
    suspend fun allPlayCounts(): List<PlayCountEntity>

    @Query(
        "SELECT id, bookmarkedAt, likedDate, inLibrary, 0 AS liked FROM album " +
            "WHERE bookmarkedAt IS NOT NULL OR likedDate IS NOT NULL OR inLibrary IS NOT NULL",
    )
    suspend fun albumMarks(): List<LibraryMark>

    @Query("SELECT id, bookmarkedAt, NULL AS likedDate, NULL AS inLibrary, 0 AS liked FROM artist WHERE bookmarkedAt IS NOT NULL")
    suspend fun artistMarks(): List<LibraryMark>

    @Query(
        "SELECT id, NULL AS bookmarkedAt, likedDate, inLibrary, liked FROM song " +
            "WHERE liked OR likedDate IS NOT NULL OR inLibrary IS NOT NULL",
    )
    suspend fun songMarks(): List<LibraryMark>

    // Clear the active profile (shared rows stay, only their flags go)

    @Query("DELETE FROM playlist WHERE id IN (:playlistIds)")
    suspend fun deletePlaylists(playlistIds: List<String>)

    @Query("DELETE FROM event")
    suspend fun deleteAllEvents()

    @Query("DELETE FROM playCount")
    suspend fun deleteAllPlayCounts()

    @Query(
        "UPDATE album SET bookmarkedAt = NULL, likedDate = NULL, inLibrary = NULL " +
            "WHERE bookmarkedAt IS NOT NULL OR likedDate IS NOT NULL OR inLibrary IS NOT NULL",
    )
    suspend fun clearAlbumMarks()

    @Query("UPDATE artist SET bookmarkedAt = NULL WHERE bookmarkedAt IS NOT NULL")
    suspend fun clearArtistMarks()

    @Query("UPDATE song SET liked = 0, likedDate = NULL, inLibrary = NULL WHERE liked OR likedDate IS NOT NULL OR inLibrary IS NOT NULL")
    suspend fun clearSongMarks()

    // Restore a profile

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun insertPlaylistEntities(playlists: List<PlaylistEntity>)

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun insertPlaylistMaps(maps: List<PlaylistSongMap>)

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun insertEvents(events: List<Event>)

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun insertPlayCounts(counts: List<PlayCountEntity>)

    @Query("SELECT id FROM song WHERE id IN (:songIds)")
    suspend fun existingSongIds(songIds: List<String>): List<String>

    @Query("UPDATE album SET bookmarkedAt = :bookmarkedAt, likedDate = :likedDate, inLibrary = :inLibrary WHERE id = :id")
    suspend fun restoreAlbumMark(
        id: String,
        bookmarkedAt: LocalDateTime?,
        likedDate: LocalDateTime?,
        inLibrary: LocalDateTime?,
    )

    @Query("UPDATE artist SET bookmarkedAt = :bookmarkedAt WHERE id = :id")
    suspend fun restoreArtistMark(
        id: String,
        bookmarkedAt: LocalDateTime?,
    )

    @Query("UPDATE song SET liked = :liked, likedDate = :likedDate, inLibrary = :inLibrary WHERE id = :id")
    suspend fun restoreSongMark(
        id: String,
        liked: Boolean,
        likedDate: LocalDateTime?,
        inLibrary: LocalDateTime?,
    )
}
