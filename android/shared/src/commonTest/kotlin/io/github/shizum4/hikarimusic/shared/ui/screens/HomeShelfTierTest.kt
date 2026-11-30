package io.github.shizum4.hikarimusic.shared.ui.screens

import kotlin.test.Test
import kotlin.test.assertEquals

class HomeShelfTierTest {
    private fun shelf(key: String, browseId: String? = null, personal: Boolean = false) =
        HomeShelf(key = key, title = key, items = emptyList(), style = HomeShelfStyle.SONG_GRID, browseId = browseId, isPersonal = personal)

    @Test
    fun personalShelvesComeBeforePopularOnes() {
        val shelves =
            listOf(
                shelf("trending"),
                shelf("section_charts", browseId = "FEmusic_charts"),
                shelf("section_generic"),
                shelf("section_mix", personal = true),
                shelf("likes_radio"),
                shelf("speed_dial"),
            )
        assertEquals(
            listOf("speed_dial", "likes_radio", "section_mix", "section_generic", "trending", "section_charts"),
            shelves.sortedBy(::homeShelfTier).map { it.key },
        )
    }
}
