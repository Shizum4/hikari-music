package io.github.shizum4.hikarimusic.android.utils

import android.app.Application
import io.github.shizum4.hikarimusic.shared.playback.PlaybackClientStats
import io.github.shizum4.hikarimusic.shared.settings.Settings

object SentryManager {
    fun initialize(application: Application) = Unit

    // Keeps the launch counter and stored counts bounded; debug builds never send them.
    suspend fun reportPlaybackClientStats() {
        PlaybackClientStats.takeReportOnLaunch()
    }

    fun setEnabled(enabled: Boolean) {
        Settings.shared.sentryEnabled = enabled
    }
}
