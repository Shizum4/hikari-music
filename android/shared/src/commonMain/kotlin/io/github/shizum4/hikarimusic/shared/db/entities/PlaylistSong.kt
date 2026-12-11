package io.github.shizum4.hikarimusic.shared.db.entities

import androidx.room3.Embedded
import androidx.room3.Relation
import io.github.shizum4.hikarimusic.shared.model.SongItem

data class PlaylistSong(
    @Embedded val map: PlaylistSongMap,
    @Relation(
        parentColumns = ["songId"],
        entityColumns = ["id"],
        entity = SongEntity::class,
    )
    val songs: List<Song>,
) {
    val song: Song
        get() = songs.last()
}

fun PlaylistSong.toSongItem(): SongItem =
    song.toSongItem().copy(
        playlistSetVideoId = map.setVideoId,
        playlistLocalMappingId = map.id,
        playlistOccurrenceId = map.setVideoId?.let { "remote:$it" } ?: "local:${map.id}",
        playlistAddedOrder = map.id,
    )
