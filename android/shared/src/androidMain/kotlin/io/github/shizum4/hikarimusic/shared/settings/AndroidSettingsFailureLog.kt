package io.github.shizum4.hikarimusic.shared.settings

import android.util.Log
import io.github.shizum4.hikarimusic.shared.youtube.playback.PlaybackEventLevel
import io.github.shizum4.hikarimusic.shared.youtube.playback.PlaybackEventLog

internal fun logSettingsFailure(
    message: String,
    error: Throwable,
) {
    PlaybackEventLog.captureApplicationFailure(PlaybackEventLevel.ERROR, "Settings", message, error)
    Log.e("Settings", message, error)
}
