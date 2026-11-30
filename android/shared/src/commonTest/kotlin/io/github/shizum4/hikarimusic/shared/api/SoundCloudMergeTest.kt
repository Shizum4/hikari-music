package io.github.shizum4.hikarimusic.shared.api

import io.github.shizum4.hikarimusic.shared.model.AlbumItem
import io.github.shizum4.hikarimusic.shared.model.ArtistItem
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

    @Test
    fun soundCloudArtistsAndAlbumsJoinTheirShelvesWithoutDuplicateNames() {
        val summaries =
            listOf(
                SearchSummary("Artists", listOf(ArtistItem("UC1", "Aimer", null))),
                SearchSummary("Albums", listOf(AlbumItem("MPRE1", "Daydream", null, listOf(ArtistTiny(null, "Aimer"))))),
            )
        val collections =
            listOf(
                ArtistItem("sc:user:1", "aimer", null),
                ArtistItem("sc:user:2", "Aimer Fan", null),
                AlbumItem("sc:set:1", "Daydream", null, listOf(ArtistTiny(null, "Aimer"))),
                AlbumItem("sc:set:2", "Daydream", null, listOf(ArtistTiny(null, "Someone"))),
            )
        val merged = mergeSoundCloudResults(summaries, emptyList(), "SoundCloud", collections)
        assertEquals(listOf("UC1", "sc:user:2"), merged[0].items.map { it.id })
        assertEquals(listOf("MPRE1", "sc:set:2"), merged[1].items.map { it.id })
    }
}
