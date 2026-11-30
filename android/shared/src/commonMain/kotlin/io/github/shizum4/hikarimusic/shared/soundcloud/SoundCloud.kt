/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.shared.soundcloud

import io.github.shizum4.hikarimusic.shared.model.AlbumItem
import io.github.shizum4.hikarimusic.shared.model.AlbumPage
import io.github.shizum4.hikarimusic.shared.model.ArtistItem
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.model.YTItem
import io.github.shizum4.hikarimusic.shared.youtube.playback.PlaybackResource

/** Local song ids for SoundCloud tracks; ':' is outside YouTube's id alphabet, so they never collide. */
const val SOUNDCLOUD_ID_PREFIX = "sc:"

fun isSoundCloudId(id: String): Boolean = id.startsWith(SOUNDCLOUD_ID_PREFIX)

fun soundCloudSongId(trackId: String): String = SOUNDCLOUD_ID_PREFIX + trackId

/** The numeric SoundCloud track id of a local `sc:` song id. */
fun soundCloudTrackId(songId: String): String = songId.removePrefix(SOUNDCLOUD_ID_PREFIX)

/** Artist (SoundCloud user) and album/playlist (SoundCloud set) ids; they start with [SOUNDCLOUD_ID_PREFIX] too. */
const val SOUNDCLOUD_USER_PREFIX = "sc:user:"
const val SOUNDCLOUD_SET_PREFIX = "sc:set:"

fun isSoundCloudUserId(id: String): Boolean = id.startsWith(SOUNDCLOUD_USER_PREFIX)

fun isSoundCloudSetId(id: String): Boolean = id.startsWith(SOUNDCLOUD_SET_PREFIX)

val SongItem.isSoundCloud: Boolean get() = isSoundCloudId(id)

/** SoundCloud without an account (PLAN.md), implemented by the Android app with NewPipeExtractor. */
interface SoundCloudSource {
    /** Full tracks only: Go+ previews and blocked tracks are left out. */
    suspend fun search(query: String): List<SongItem>

    /** A playable stream for a local `sc:` song id. */
    suspend fun stream(songId: String): PlaybackResource

    /** Canonical public permalink for a track, album or artist. */
    suspend fun permalink(id: String): String?

    /** A track for a soundcloud.com or on.soundcloud.com link, null when the link is not a track. */
    suspend fun track(url: String): SongItem?

    /** Artists ([ArtistItem]) and albums ([AlbumItem]) matching [query], with `sc:user:` / `sc:set:` ids. */
    suspend fun searchCollections(query: String): List<YTItem>

    /** The page of an `sc:user:` id. */
    suspend fun artist(id: String): SoundCloudArtist

    /** An `sc:set:` id (album or playlist) as an album page. */
    suspend fun set(id: String): AlbumPage
}

/** A SoundCloud user: albums are sets of kind album, playlists the other sets. */
data class SoundCloudArtist(
    val artist: ArtistItem,
    val tracks: List<SongItem>,
    val albums: List<AlbumItem>,
    val playlists: List<AlbumItem>,
)
