package io.github.shizum4.hikarimusic.android.listentogether

import io.github.shizum4.hikarimusic.shared.listentogether.ListenTogetherTrackResolver
import io.github.shizum4.hikarimusic.shared.listentogether.toSongItem
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.soundcloud.isSoundCloudId

internal fun androidListenTogetherTrackResolver(
    metadata: suspend (String) -> SongItem?,
    fallbackArtist: suspend () -> String,
): ListenTogetherTrackResolver =
    ListenTogetherTrackResolver { track ->
        // SoundCloud tracks have no YouTube metadata: the room's own fields are all there is.
        (if (isSoundCloudId(track.id)) null else metadata(track.id)) ?: track.toSongItem(
            fallbackArtist = fallbackArtist(),
            omitNonPositiveDuration = true,
        )
    }
