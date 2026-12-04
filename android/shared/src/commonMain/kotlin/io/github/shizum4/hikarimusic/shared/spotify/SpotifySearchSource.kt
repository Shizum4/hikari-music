package io.github.shizum4.hikarimusic.shared.spotify

import io.github.shizum4.hikarimusic.shared.model.SongItem

interface SpotifySearchSource {
    val configured: Boolean

    suspend fun searchSongs(query: String): List<SongItem>
}

fun isSpotifyTrackId(id: String): Boolean =
    id.startsWith("spotify:") &&
        id.length == 30 &&
        id.drop(8).all { it in 'A'..'Z' || it in 'a'..'z' || it in '0'..'9' }
