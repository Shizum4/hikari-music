package io.github.shizum4.hikarimusic.shared.api

class PlaylistNotFoundException(
    val playlistId: String,
) : Exception()
