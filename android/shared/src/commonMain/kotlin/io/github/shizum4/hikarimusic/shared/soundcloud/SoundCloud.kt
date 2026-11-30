/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.shared.soundcloud

import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.youtube.playback.PlaybackResource

/** Local song ids for SoundCloud tracks; ':' is outside YouTube's id alphabet, so they never collide. */
const val SOUNDCLOUD_ID_PREFIX = "sc:"

fun isSoundCloudId(id: String): Boolean = id.startsWith(SOUNDCLOUD_ID_PREFIX)

fun soundCloudSongId(trackId: String): String = SOUNDCLOUD_ID_PREFIX + trackId

/** The numeric SoundCloud track id of a local `sc:` song id. */
fun soundCloudTrackId(songId: String): String = songId.removePrefix(SOUNDCLOUD_ID_PREFIX)

val SongItem.isSoundCloud: Boolean get() = isSoundCloudId(id)

/** SoundCloud without an account (PLAN.md), implemented by the Android app with NewPipeExtractor. */
interface SoundCloudSource {
    /** Full tracks only: Go+ previews and blocked tracks are left out. */
    suspend fun search(query: String): List<SongItem>

    /** A playable stream for a local `sc:` song id. */
    suspend fun stream(songId: String): PlaybackResource

    /** A track for a soundcloud.com or on.soundcloud.com link, null when the link is not a track. */
    suspend fun track(url: String): SongItem?
}
