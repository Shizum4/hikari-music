package io.github.shizum4.hikarimusic.android.playback

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class MoveDownloadsTest {
    @Test
    fun movedFileIsCommittedBeforeTheOriginalIsDeleted() =
        runBlocking {
            val events = mutableListOf<String>()
            val path =
                replaceStoredAudio(
                    previousPath = "/old/song.m4a",
                    publish = { "content://tree/new/song.m4a".also { events += "publish" } },
                    commit = { events += "commit $it" },
                    delete = { events += "delete $it"; true },
                )
            assertEquals("content://tree/new/song.m4a", path)
            assertEquals(listOf("publish", "commit content://tree/new/song.m4a", "delete /old/song.m4a"), events)
        }

    @Test
    fun aFailedVerificationKeepsTheOriginalAndDropsTheCopy() {
        val deleted = mutableListOf<String>()
        assertThrows(IllegalStateException::class.java) {
            runBlocking {
                replaceStoredAudio(
                    previousPath = "/old/song.m4a",
                    publish = { "/new/song.m4a" },
                    commit = { check(false) { "Moved audio is 10 bytes, expected 20" } },
                    delete = { deleted += it; true },
                )
            }
        }
        assertEquals(listOf("/new/song.m4a"), deleted)
    }

    @Test
    fun aFailedCopyDeletesNothing() {
        val deleted = mutableListOf<String>()
        assertThrows(IllegalStateException::class.java) {
            runBlocking {
                replaceStoredAudio(
                    previousPath = "/old/song.m4a",
                    publish = { error("Could not write audio to custom folder") },
                    commit = {},
                    delete = { deleted += it; true },
                )
            }
        }
        assertEquals(emptyList<String>(), deleted)
    }
}
