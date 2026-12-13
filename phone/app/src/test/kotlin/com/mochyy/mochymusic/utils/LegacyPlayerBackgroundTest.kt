package com.mochyy.mochymusic.utils

import com.mochyy.mochymusic.constants.PlayerBackgroundStyle
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class LegacyPlayerBackgroundTest {
    @Test
    fun convertsOrdinalsFromThePreviousHikariPlayer() {
        assertEquals(PlayerBackgroundStyle.COVER_GRADIENT, legacyPlayerBackground(0))
        assertEquals(PlayerBackgroundStyle.SOLID, legacyPlayerBackground(1))
        assertEquals(PlayerBackgroundStyle.COVER_GRADIENT, legacyPlayerBackground(2))
        assertEquals(PlayerBackgroundStyle.AMBIENT, legacyPlayerBackground(3))
        assertEquals(PlayerBackgroundStyle.AMBIENT, legacyPlayerBackground(4))
    }

    @Test
    fun leavesCurrentNamesAndUnknownValuesAlone() {
        assertNull(legacyPlayerBackground(PlayerBackgroundStyle.SOLID.name))
        assertNull(legacyPlayerBackground(99))
    }
}
