package io.github.shizum4.hikarimusic.shared.youtube.playback

import kotlin.concurrent.Volatile
import kotlin.time.Clock

object WebPoTokenHealth {
    const val TOKENLESS_AUDIO_CLIENT = "VISIONOS_0_1"
    const val TOKENLESS_AUDIO_PROFILE = "VISIONOS_0_1__nopo"
    private const val REJECTION_TTL_MS = 30 * 60_000L

    @Volatile
    private var rejectedUntilMs = 0L

    fun recordRejection(nowMs: Long = Clock.System.now().toEpochMilliseconds()) {
        rejectedUntilMs = nowMs + REJECTION_TTL_MS
    }

    fun tokensRejected(nowMs: Long = Clock.System.now().toEpochMilliseconds()): Boolean = nowMs < rejectedUntilMs

    internal fun reset() {
        rejectedUntilMs = 0L
    }
}
