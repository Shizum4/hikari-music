package io.github.shizum4.hikarimusic.android.playback

import java.io.IOException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test

class SongDownloadRetryTest {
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
