package io.github.shizum4.hikarimusic.android.soundcloud

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Test

class SoundCloudSearchTest {
    // Reduced api-v2 search/tracks answer: one full track, one Go+ preview, one snipped-only, one blocked.
    private val response =
        """
        {"collection":[
          {"kind":"track","id":123,"title":"Song","policy":"ALLOW","streamable":true,"duration":30000,"full_duration":215000,
           "artwork_url":"https://i1.sndcdn.com/artworks-x-large.jpg","user":{"username":"Artist","avatar_url":"https://a"},
           "media":{"transcodings":[{"url":"u","snipped":false,"format":{"protocol":"progressive","mime_type":"audio/mpeg"}}]}},
          {"kind":"track","id":124,"title":"Preview","policy":"SNIP","streamable":true,"duration":30000,
           "media":{"transcodings":[{"url":"u","snipped":true}]}},
          {"kind":"track","id":125,"title":"Snipped","policy":"MONETIZE","streamable":true,"duration":30000,
           "media":{"transcodings":[{"url":"u","snipped":true}]}},
          {"kind":"track","id":126,"title":"Blocked","policy":"BLOCK","streamable":true,"duration":1000,
           "media":{"transcodings":[{"url":"u","snipped":false}]}},
          {"kind":"user","id":7,"username":"someone"}
        ]}
        """.trimIndent()

    @Test
    fun keepsOnlyFullTracksWithLocalIds() {
        val songs = NewPipeSoundCloud.parseSearch(Json.parseToJsonElement(response).jsonObject)
        assertEquals(listOf("sc:123"), songs.map { it.id })
        val song = songs.single()
        assertEquals("Artist", song.artists.single().name)
        assertEquals(215L, song.duration)
        assertEquals("https://i1.sndcdn.com/artworks-x-t500x500.jpg", song.thumbnail)
        assertEquals(null, song.album)
    }

    @Test
    fun labelUploadsUseThePublisherArtistAndAlbum() {
        val labelUpload =
            """
            {"collection":[{"kind":"track","id":9,"title":"Song","policy":"MONETIZE","duration":215000,
              "user":{"username":"some-label"},"publisher_metadata":{"artist":"Aimer","album_title":"Daydream"},
              "media":{"transcodings":[{"url":"u","snipped":false}]}}]}
            """.trimIndent()
        val song = NewPipeSoundCloud.parseSearch(Json.parseToJsonElement(labelUpload).jsonObject).single()
        assertEquals("Aimer", song.artists.single().name)
        assertEquals("Daydream", song.album?.name)
    }
}
