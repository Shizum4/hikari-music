package io.github.shizum4.hikarimusic.shared.api

import io.github.shizum4.hikarimusic.shared.model.SongItem
import kotlin.test.Test
import kotlin.test.assertEquals

class ArtistSectionCapTest {
    private fun song(id: String) = SongItem(id = id, title = id, thumbnail = null, artists = emptyList(), album = null)

    @Test
    fun dropsRepeatsAndCapsShelves() {
        val sections =
            buildMap {
                put("header", listOf(song("h")))
                put("Songs", listOf(song("a"), song("b")))
                put("Videos", listOf(song("a")))
                repeat(12) { put("Shelf $it", listOf(song("s$it"))) }
            }
        val capped = capArtistSections(sections)
        assertEquals(listOf("header", "Songs") + (0 until ARTIST_SECTION_LIMIT - 1).map { "Shelf $it" }, capped.keys.toList())
    }
}
