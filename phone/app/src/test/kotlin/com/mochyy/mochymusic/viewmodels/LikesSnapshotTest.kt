package com.mochyy.mochymusic.viewmodels

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LikesSnapshotTest {
    @Test
    fun recognizesAnOlderCopyWithExtraSongs() {
        val likes = (1..1996).map(Int::toString).toSet()
        val archive = (1..2004).map(Int::toString).toSet()

        assertTrue(isLikesSnapshot(archive, likes))
    }

    @Test
    fun keepsDistinctOrSmallPlaylistsSeparate() {
        val likes = (1..2000).map(Int::toString).toSet()
        assertFalse(isLikesSnapshot((1..1500).map(Int::toString).toSet(), likes))
        assertFalse(isLikesSnapshot(setOf("1"), setOf("1")))
        assertFalse(isLikesSnapshot(emptySet(), likes))
    }
}
