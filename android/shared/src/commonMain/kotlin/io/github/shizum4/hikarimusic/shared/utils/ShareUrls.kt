package io.github.shizum4.hikarimusic.shared.utils

import io.github.shizum4.hikarimusic.shared.settings.Settings
import io.github.shizum4.hikarimusic.shared.settings.SongShareLink

import io.github.shizum4.hikarimusic.shared.soundcloud.SoundCloudSource
import io.github.shizum4.hikarimusic.shared.soundcloud.isSoundCloudId
import org.koin.mp.KoinPlatform

object ShareUrls {
    suspend fun resolveMedia(id: String, youtube: () -> String): String? =
        if (isSoundCloudId(id)) {
            KoinPlatform.getKoinOrNull()?.getOrNull<SoundCloudSource>()?.permalink(id)
        } else {
            youtube()
        }
    private const val MUSIC_DOMAIN = "https://music.youtube.com"

    /** Link for sharing a song in the format chosen in settings. song.link has no timestamps, so those stay on YouTube Music. */
    fun song(
        videoId: String,
        startSeconds: Long? = null,
    ): String =
        if (startSeconds == null && Settings.shared.songShareLink == SongShareLink.SONG_LINK.name) {
            "https://song.link/y/$videoId"
        } else {
            youtubeMusicSong(videoId, startSeconds)
        }

    fun youtubeMusicSong(
        videoId: String,
        startSeconds: Long? = null,
    ): String = "$MUSIC_DOMAIN/watch?v=$videoId" + (startSeconds?.let { "&t=${it.coerceAtLeast(0)}s" } ?: "")

    fun party(
        roomCode: String,
        usePartyParam: Boolean = true,
    ): String =
        if (usePartyParam) {
            "hikarimusic://party?r=$roomCode"
        } else {
            "hikarimusic://listen?code=$roomCode"
        }

    fun playlist(playlistId: String): String = "$MUSIC_DOMAIN/playlist?list=${playlistId.removePrefix("VL")}"

    fun album(albumId: String): String = "$MUSIC_DOMAIN/browse/$albumId"

    fun artist(artistId: String): String = "$MUSIC_DOMAIN/channel/$artistId"

    fun podcast(podcastId: String): String = "$MUSIC_DOMAIN/browse/$podcastId"
}
