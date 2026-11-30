package io.github.shizum4.hikarimusic.shared.api

import io.github.shizum4.hikarimusic.shared.model.ArtistTiny
import io.github.shizum4.hikarimusic.shared.model.SearchSummary
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.soundcloud.mergeSoundCloudResults
import kotlin.test.Test
import kotlin.test.assertEquals

class SoundCloudMergeTest {
    private fun song(id: String, title: String, artist: String, seconds: Long?) =
        SongItem(id = id, title = title, thumbnail = null, artists = listOf(ArtistTiny(null, artist)), album = null, duration = seconds)

    @Test
    fun youTubeWinsDuplicatesAndTheRestJoinTheSongsShelf() {
        val summaries =
            listOf(
                SearchSummary("Top result", listOf(song("yt1", "Kataomoi", "Aimer", 240)), isTopResult = true),
                SearchSummary("Songs", listOf(song("yt1", "Kataomoi", "Aimer", 240))),
            )
        val soundCloud =
            listOf(
                song("sc:1", "Kataomoi (Official Audio)", "Aimer Official", 242),
                song("sc:2", "Kataomoi", "Aimer", 120),
                song("sc:3", "Kataomoi remix", "dj", 200),
                song("sc:4", "Kataomoi Remix", "DJ", 201),
            )
        val merged = mergeSoundCloudResults(summaries, soundCloud, "SoundCloud")
        assertEquals(listOf("yt1", "sc:2", "sc:3"), merged[1].items.map { it.id })
        assertEquals(2, merged.size)
    }

    @Test
    fun noYouTubeSongsGivesASoundCloudShelf() {
        val merged = mergeSoundCloudResults(emptyList(), listOf(song("sc:1", "a", "b", 10)), "SoundCloud")
        assertEquals("SoundCloud", merged.single().title)
    }
}
