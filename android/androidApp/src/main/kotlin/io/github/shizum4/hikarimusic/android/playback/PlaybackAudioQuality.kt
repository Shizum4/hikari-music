package io.github.shizum4.hikarimusic.android.playback

import com.metrolist.innertubex.extraction.AudioQuality
import io.github.shizum4.hikarimusic.shared.settings.Settings

internal fun playbackAudioQuality(): AudioQuality =
    try {
        AudioQuality.valueOf(Settings.shared.audioQuality)
    } catch (_: IllegalArgumentException) {
        AudioQuality.AUTO
    }
