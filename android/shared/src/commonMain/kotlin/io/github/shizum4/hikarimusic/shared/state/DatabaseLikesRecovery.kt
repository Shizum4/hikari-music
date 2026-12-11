package io.github.shizum4.hikarimusic.shared.state

import io.github.shizum4.hikarimusic.shared.api.SongVote
import io.github.shizum4.hikarimusic.shared.backup.shouldMigrateDatabaseLikes
import io.github.shizum4.hikarimusic.shared.constants.DatabaseLikesRecoveryVersionKey
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.settings.Settings
import kotlinx.serialization.json.Json

internal const val DATABASE_LIKES_RECOVERY_VERSION = 4

private fun Settings.hasAccountLikes(): Boolean =
    credentialsPending || innerTubeCookie.isNotBlank() || dataSyncId.isNotBlank() ||
        (likedSongsOrderAccount.isNotBlank() && !likedSongsOrderAccount.startsWith("signed-out|"))

internal fun Settings.recoverDatabaseLikes(
    databaseLikesOldestFirst: List<SongItem>,
    currentSongs: List<SongItem>? = null,
    currentRecency: List<String>? = null,
): Boolean {
    if (databaseLikesRecoveryVersion >= DATABASE_LIKES_RECOVERY_VERSION) return false
    if (credentialsPending) return false
    val accountLikes = hasAccountLikes()
    val existing = currentSongs ?: Json.decodeFromString<List<SongItem>>(likedSongsJson)
    if ((accountLikes && likedSongsOrderAccount.isNotBlank() && existing.isNotEmpty() && innerTubeCookie.isBlank()) ||
        (!accountLikes && databaseLikesRecoveryVersion >= 1)
    ) {
        databaseLikesRecoveryVersion = DATABASE_LIKES_RECOVERY_VERSION
        flush()
        return false
    }

    val votes = Json.decodeFromString<Map<String, SongVote>>(pendingSongVotesJson)
    val excluded = votes.filterValues { it != SongVote.LIKE }.keys + dislikedSongIds.split(",")
    val ids = existing.mapTo(hashSetOf(), SongItem::id)
    val missing = databaseLikesOldestFirst.asReversed().filter { it.id !in excluded && ids.add(it.id) }
    val recovered = existing + missing
    val previousRecency = currentRecency ?: Json.decodeFromString<List<String>>(likedSongsRecencyJson)
    val recency = (previousRecency.filter { it in ids } + recovered.map(SongItem::id)).distinct()
    likedSongsJson = Json.encodeToString(recovered)
    likedSongIds = recovered.joinToString(",", transform = SongItem::id)
    likedSongsRecencyJson = Json.encodeToString(recency)
    flush()
    databaseLikesRecoveryVersion = DATABASE_LIKES_RECOVERY_VERSION
    flush()
    return true
}

fun Settings.restoreDatabaseLikes(
    databaseLikesOldestFirst: List<SongItem>,
    restoredSettingKeys: Set<String>?,
) {
    if (DatabaseLikesRecoveryVersionKey !in restoredSettingKeys.orEmpty()) databaseLikesRecoveryVersion = 0
    if (shouldMigrateDatabaseLikes(restoredSettingKeys)) {
        if (!hasAccountLikes()) {
            recoverDatabaseLikes(databaseLikesOldestFirst, emptyList(), emptyList())
            return
        }
        likedSongsJson = Json.encodeToString(databaseLikesOldestFirst)
        likedSongIds = databaseLikesOldestFirst.joinToString(",", transform = SongItem::id)
    } else if (hasAccountLikes()) {
        databaseLikesRecoveryVersion = DATABASE_LIKES_RECOVERY_VERSION
        flush()
        return
    }
    recoverDatabaseLikes(databaseLikesOldestFirst)
}
