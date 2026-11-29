package com.metrolist.android.listentogether

import com.metrolist.shared.listentogether.ListenTogetherTrackResolver
import com.metrolist.shared.listentogether.toSongItem
import com.metrolist.shared.model.SongItem
import com.metrolist.shared.soundcloud.isSoundCloudId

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
