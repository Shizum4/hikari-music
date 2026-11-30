package io.github.shizum4.hikarimusic.shared.db.entities

import androidx.room3.ColumnInfo
import androidx.room3.DatabaseView

@DatabaseView(
    viewName = "playlist_song_map_preview",
    value = "SELECT * FROM playlist_song_map WHERE position <= 3 ORDER BY position",
)
data class PlaylistSongMapPreview(
    @ColumnInfo(index = true) val playlistId: String,
    @ColumnInfo(index = true) val songId: String,
    @ColumnInfo(name = "position") val idInPlaylist: Int = 0,
)
