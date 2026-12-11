package io.github.shizum4.hikarimusic.shared.api.lastfm

import io.github.shizum4.hikarimusic.shared.settings.Settings
import io.github.shizum4.hikarimusic.shared.state.GlobalYouTube
import io.github.shizum4.hikarimusic.shared.utils.Logger
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlin.time.Clock

object LastFmHistoryCache {
    private val mutex = Mutex()
    private var user: String? = null
    private var sinceMs = Long.MAX_VALUE
    private var untilMs = Long.MIN_VALUE
    private var listens: List<LastFmListen> = emptyList()
    private var refreshedAtMs = Long.MIN_VALUE

    suspend fun listens(
        sinceMs: Long,
        untilMs: Long,
    ): List<LastFmListen> {
        val connected =
            Settings.shared.lastFmUsername.takeIf {
                it.isNotBlank() && Settings.shared.lastFmSession.isNotBlank() && !Settings.shared.lastFmSessionExpired
            } ?: return emptyList()
        return mutex.withLock {
            try {
                val now = Clock.System.now().toEpochMilliseconds()
                if (connected != user || sinceMs < this.sinceMs || sinceMs > this.untilMs) {
                    user = null
                    listens = fetch(connected, sinceMs, untilMs)
                    user = connected
                    this.sinceMs = sinceMs
                    this.untilMs = minOf(untilMs, now)
                    refreshedAtMs = now
                } else if (untilMs > this.untilMs &&
                    (this.untilMs < refreshedAtMs - REFRESH_INTERVAL_MS || now - refreshedAtMs >= REFRESH_INTERVAL_MS)
                ) {
                    val from = maxOf(this.sinceMs, this.untilMs - LATE_SCROBBLE_WINDOW_MS)
                    listens = listens.filter { it.timestampMs < from } + fetch(connected, from, untilMs)
                    this.untilMs = minOf(untilMs, now)
                    refreshedAtMs = now
                }
                listens.filter { it.timestampMs in sinceMs..untilMs }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                Logger.w(TAG, "Last.fm history unavailable for statistics", error)
                emptyList()
            }
        }
    }

    private suspend fun fetch(
        user: String,
        sinceMs: Long,
        untilMs: Long,
    ) = LastFM.getListeningHistory(GlobalYouTube.client, user, sinceMs, untilMs).getOrThrow()

    private const val TAG = "LastFmHistoryCache"
    private const val REFRESH_INTERVAL_MS = 5 * 60_000L
    private const val LATE_SCROBBLE_WINDOW_MS = 14 * 24 * 60 * 60_000L
}
