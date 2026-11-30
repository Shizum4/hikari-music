package io.github.shizum4.hikarimusic.shared.youtube.playback

import io.github.shizum4.hikarimusic.shared.model.SongItem

fun interface LocalAudioSource {
    suspend fun resolve(
        videoId: String,
        song: SongItem?,
    ): PlaybackResource?
}
