package io.github.shizum4.hikarimusic.shared.model

internal fun PlaylistItem.isLikedMusicPlaylist(): Boolean = id.isLikedMusicPlaylistId()

internal fun PlaylistItem.isSystemPlaylist(): Boolean = id.isSystemPlaylistId()

internal fun String.isSystemPlaylistId(): Boolean =
    isLikedMusicPlaylistId() || equals("RDPN", true) || equals("VLRDPN", true) || equals("SE", true) || equals("VLSE", true)

private fun String.isLikedMusicPlaylistId(): Boolean = equals("LM", true) || equals("VLLM", true) || startsWith("LM:")
