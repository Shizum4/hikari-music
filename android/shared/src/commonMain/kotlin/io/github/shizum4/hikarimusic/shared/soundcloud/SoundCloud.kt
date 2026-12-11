
package io.github.shizum4.hikarimusic.shared.soundcloud

import io.github.shizum4.hikarimusic.shared.model.AlbumItem
import io.github.shizum4.hikarimusic.shared.model.AlbumPage
import io.github.shizum4.hikarimusic.shared.model.ArtistItem
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.model.YTItem
import io.github.shizum4.hikarimusic.shared.youtube.playback.PlaybackResource

const val SOUNDCLOUD_ID_PREFIX = "sc:"

fun isSoundCloudId(id: String): Boolean = id.startsWith(SOUNDCLOUD_ID_PREFIX)

fun soundCloudSongId(trackId: String): String = SOUNDCLOUD_ID_PREFIX + trackId

fun soundCloudTrackId(songId: String): String = songId.removePrefix(SOUNDCLOUD_ID_PREFIX)

const val SOUNDCLOUD_USER_PREFIX = "sc:user:"
const val SOUNDCLOUD_SET_PREFIX = "sc:set:"

fun isSoundCloudUserId(id: String): Boolean = id.startsWith(SOUNDCLOUD_USER_PREFIX)

fun isSoundCloudSetId(id: String): Boolean = id.startsWith(SOUNDCLOUD_SET_PREFIX)

val SongItem.isSoundCloud: Boolean get() = isSoundCloudId(id)

interface SoundCloudSource {
    suspend fun search(query: String): List<SongItem>

    suspend fun stream(songId: String): PlaybackResource

    suspend fun permalink(id: String): String?

    suspend fun resolve(url: String): YTItem?

    suspend fun searchCollections(query: String): List<YTItem>

    suspend fun artist(id: String): SoundCloudArtist

    suspend fun set(id: String): AlbumPage
}

data class SoundCloudArtist(
    val artist: ArtistItem,
    val tracks: List<SongItem>,
    val albums: List<AlbumItem>,
    val playlists: List<AlbumItem>,
)
