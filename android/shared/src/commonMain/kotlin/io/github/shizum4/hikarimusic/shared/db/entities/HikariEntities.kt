
package io.github.shizum4.hikarimusic.shared.db.entities

import androidx.room3.Entity
import androidx.room3.Index
import androidx.room3.PrimaryKey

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

@Entity(tableName = "hikari_profile_stash")
data class HikariProfileStash(
    @PrimaryKey val profileId: String,
    val json: String,
)

@Entity(tableName = "hikari_meta")
data class HikariMeta(
    @PrimaryKey val key: String,
    val value: String,
)
