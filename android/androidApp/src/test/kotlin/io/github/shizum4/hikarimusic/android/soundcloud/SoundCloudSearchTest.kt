package io.github.shizum4.hikarimusic.android.soundcloud

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import okhttp3.HttpUrl.Companion.toHttpUrl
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
    fun readsCurrentClientIdSpellingsAfterTheOldRangeLimit() {
        val id = "abcdefghijklmnopqrstuvwxyz123456"
        val script = " ".repeat(50_001) + """{"client_id":'$id'}"""
        assertEquals(id, NewPipeSoundCloud.parseClientId(script))
        assertEquals(id, NewPipeSoundCloud.parseClientId("""{client_id:"$id"}"""))
        assertEquals(null, NewPipeSoundCloud.parseClientId("""{client_id:"truncated"}"""))
    }

    @Test
    fun setLinksRetryWithTrailingSlugWordsDropped() {
        val url = "https://soundcloud.com/user-262155908/sets/bienvenidos-al-mundo-de-los-ignorantes".toHttpUrl()
        assertEquals(
            listOf(
                "https://soundcloud.com/user-262155908/sets/bienvenidos-al-mundo-de-los-ignorantes",
                "https://soundcloud.com/user-262155908/sets/bienvenidos-al-mundo-de-los",
                "https://soundcloud.com/user-262155908/sets/bienvenidos-al-mundo-de",
                "https://soundcloud.com/user-262155908/sets/bienvenidos-al-mundo",
            ),
            NewPipeSoundCloud.setResolveCandidates(url).map { it.toString() },
        )
        val track = "https://soundcloud.com/elantisocial/el-parking-de-ayer".toHttpUrl()
        assertEquals(listOf(track.toString()), NewPipeSoundCloud.setResolveCandidates(track).map { it.toString() })
    }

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

    @Test
    fun usersAndSetsGetPageIdsAndTrackArtistsLinkTheUploader() {
        val set =
            Json.parseToJsonElement(
                """
                {"id":55,"title":"Daydream","set_type":"album","release_date":"2016-09-14T00:00:00Z","track_count":2,
                 "user":{"id":7,"username":"Aimer"},"tracks":[{"id":1,"artwork_url":"https://i1.sndcdn.com/artworks-a-large.jpg"}]}
                """.trimIndent(),
            ).jsonObject
        val album = NewPipeSoundCloud.parseSet(set)!!
        assertEquals("sc:set:55", album.id)
        assertEquals("sc:user:7", album.artists.single().id)
        assertEquals("2016", album.year)
        assertEquals("Album", album.type)
        assertEquals("https://i1.sndcdn.com/artworks-a-t500x500.jpg", album.thumbnail)
        val user = NewPipeSoundCloud.parseUser(Json.parseToJsonElement("""{"id":7,"username":"Aimer"}""").jsonObject)!!
        assertEquals("sc:user:7", user.id)
        val track = NewPipeSoundCloud.parseSearch(Json.parseToJsonElement(response).jsonObject).single()
        assertEquals(null, track.artists.single().id) // the fixture's user has no id
    }
}
