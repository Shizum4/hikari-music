/**
 * Hikari Music, GPL-3.0
 */

package com.metrolist.shared.db.daos

import androidx.room3.Dao
import androidx.room3.Query

/** Queries for Hikari Music's download-first library. */
@Dao
interface HikariDao {
    /** 0-based position of [songId] in [albumId], the source of the file name's track number. */
    @Query("SELECT `index` FROM song_album_map WHERE songId = :songId AND albumId = :albumId LIMIT 1")
    suspend fun albumTrackIndex(
        songId: String,
        albumId: String,
    ): Int?
}
