package io.github.shizum4.hikarimusic.shared.utils

import kotlin.time.Clock

object HikariClock {
    fun nowMs(): Long = Clock.System.now().toEpochMilliseconds()
}
