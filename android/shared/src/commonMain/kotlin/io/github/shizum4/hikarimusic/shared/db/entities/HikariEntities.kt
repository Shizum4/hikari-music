/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.shared.db.entities

import androidx.room3.Entity
import androidx.room3.Index
import androidx.room3.PrimaryKey

/**
 * One profile wanting one song on disk: protocol `downloads` (key `yt:<songId>`, `at` in ms, tombstone when [deleted]).
 * Kept for every profile at once, outside the profile swap, so a file is deleted only when no live row is left.
 */
@Entity(
    tableName = "hikari_download",
    primaryKeys = ["profileId", "songId"],
    indices = [Index(value = ["songId"])],
)
data class HikariDownload(
    val profileId: String,
    val songId: String,
    val at: Long,
    val deleted: Boolean = false,
)

/** The library of a profile that is not the active one (JSON of `ProfileStash`). The active profile lives in Metrolist's tables. */
@Entity(tableName = "hikari_profile_stash")
data class HikariProfileStash(
    @PrimaryKey val profileId: String,
    val json: String,
)

/** Small state that must change in the same transaction as a profile swap (which profile owns the live tables). */
@Entity(tableName = "hikari_meta")
data class HikariMeta(
    @PrimaryKey val key: String,
    val value: String,
)
