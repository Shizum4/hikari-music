package io.github.shizum4.hikarimusic.shared.db.entities

import androidx.room3.Embedded
import androidx.room3.Relation

data class EventWithSong(
    @Embedded
    val event: Event,
    @Relation(
        entity = SongEntity::class,
        parentColumns = ["songId"],
        entityColumns = ["id"],
    )
    val songs: List<Song>,
    @Relation(parentColumns = ["id"], entityColumns = ["eventId"])
    val snapshots: List<HistorySnapshot> = emptyList(),
) {
    val song: Song
        get() = songs.last()
    val snapshot: HistorySnapshot?
        get() = snapshots.lastOrNull()
}
