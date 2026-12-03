package io.github.shizum4.hikarimusic.android.playback

import io.github.shizum4.hikarimusic.shared.model.SongItem
import java.io.IOException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test

class SongDownloadRetryTest {
    @Test
    fun explicitBatchReordersWaitingAndRetriedSongsButKeepsTheRunningTrack() {
        fun song(id: String) = SongItem(id, id, thumbnail = null, artists = emptyList(), album = null)
        val running = DownloadRequest(song("X"), enqueuedAt = 1, state = DownloadQueueState.RUNNING)
        val failed = DownloadRequest(song("P"), enqueuedAt = 1, state = DownloadQueueState.FAILED)
        val waiting = DownloadRequest(song("H"), enqueuedAt = 1)
        val unrelated = DownloadRequest(song("U"), enqueuedAt = 1)
        val sorted = listOf(song("Y"), waiting.song, failed.song, running.song)

        val queue = mergeDownloadQueue(listOf(running, failed, waiting, unrelated), sorted, 2, inDisplayOrder = true)
        assertEquals(running, queue.first())
        assertEquals(listOf("U", "Y", "H", "P"), queue.filter { it.state == DownloadQueueState.QUEUED }.map { it.song.id })
    }

    @Test
    fun retryAllSkipsBlockedTracksButAnExplicitRetryAllowsThem() {
        val song = SongItem("blocked", "Blocked", thumbnail = null, artists = emptyList(), album = null)
        val request = DownloadRequest(song, enqueuedAt = 1, state = DownloadQueueState.FAILED, attemptCount = 4)
        assertEquals(listOf(request), retryDownloadQueue(listOf(request), null) { true })
        assertEquals(DownloadQueueState.QUEUED, retryDownloadQueue(listOf(request), song.id) { true }.single().state)
    }

    @Test
    fun resolverAndTransferFailuresBothRetryBeforeCompleting() =
        runBlocking {
            val refreshes = mutableListOf<Boolean>()
            var transfers = 0

            downloadWithResourceRefresh(
                resolve = { refresh ->
                    refreshes += refresh
                    if (refreshes.size == 1) throw IOException("Source temporarily unavailable")
                    "audio"
                },
            ) { resource ->
                assertEquals("audio", resource)
                if (++transfers == 1) throw DownloadTransferException(IOException("Connection interrupted"))
            }

            assertEquals(listOf(false, true, true), refreshes)
            assertEquals(2, transfers)
        }
}
