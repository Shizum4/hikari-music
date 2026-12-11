package io.github.shizum4.hikarimusic.shared.playback

import io.github.shizum4.hikarimusic.shared.model.SongItem

data class QueuePlaybackRequest(
    val requestId: Long,
    val song: SongItem,
    val positionMs: Long = 0L,
    val resumePlayback: Boolean = true,
    val backward: Boolean = false,
)
