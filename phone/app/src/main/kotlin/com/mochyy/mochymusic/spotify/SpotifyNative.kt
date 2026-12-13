// the librespot library (phone/spotify-native), loaded only if it was built into the app; without it Spotify playback stays off and songs play from youtube as before

package com.mochyy.mochymusic.spotify

import androidx.annotation.Keep

@Keep
internal object SpotifyNative {
    /** false in a build that was made without phone/spotify-native/build-android.sh having run */
    val available: Boolean = runCatching { System.loadLibrary("hikari_spotify") }.isSuccess

    external fun connect(directory: String, clientId: String, token: String?): String
    external fun disconnect()
    external fun search(query: String): String

    external fun open(id: String, positionMs: Int): Long
    external fun read(handle: Long): ByteArray?
    external fun close(handle: Long)
}
