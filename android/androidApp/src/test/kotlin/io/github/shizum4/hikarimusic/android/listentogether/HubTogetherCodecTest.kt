package io.github.shizum4.hikarimusic.android.listentogether

import io.github.shizum4.hikarimusic.shared.listentogether.network.HubClientFrame
import io.github.shizum4.hikarimusic.shared.listentogether.network.HubFrame
import io.github.shizum4.hikarimusic.shared.listentogether.network.HubTogetherCodec
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class HubTogetherCodecTest {
    private val fixtures = File("../../protocol/fixtures")
    private val clientTypes = setOf("join", "leave")

    private fun together(dir: String) = File(fixtures, dir).listFiles { file -> file.name.startsWith("together.") }.orEmpty().sorted()

    /** Client frames are the `-client` fixtures plus join and leave; the rest come from the hub. */
    private fun isClientFixture(file: File) = file.name.endsWith("-client.json") || clientTypes.any { file.name.startsWith("together.$it") }

    @Test
    fun clientFixturesRoundTripThroughTheEncoder() {
        val files = together("valid").filter(::isClientFixture)
        assertTrue("client fixtures found", files.size >= 6)
        for (file in files) {
            val text = file.readText()
            val frame = HubTogetherCodec.decodeClient(text)
            assertNotNull(file.name, frame)
            frame!!
            assertEquals(file.name, Json.parseToJsonElement(text), Json.parseToJsonElement(HubTogetherCodec.encode(frame)))
        }
    }

    @Test
    fun hubFixturesDecode() {
        val files = together("valid").filterNot(::isClientFixture)
        assertTrue("hub fixtures found", files.size >= 6)
        for (file in files) assertNotNull(file.name, HubTogetherCodec.decode(file.readText()))

        val welcome = HubTogetherCodec.decode(File(fixtures, "valid/together.welcome.json").readText()) as HubFrame.Welcome
        assertEquals("K7QX2M", welcome.room)
        assertEquals(1764370000500L, welcome.now)
        assertEquals(listOf("Shizu", "Phone"), welcome.members)
        val state = welcome.state!!
        assertEquals("dQw4w9WgXcQ", state.track.id)
        assertEquals("seconds on the wire, milliseconds in TrackInfo", 240_000L, state.track.duration)
        assertEquals(61250L, state.position)
        assertEquals(1764370000000L, state.at)
        assertEquals("sc: tracks get the app's SoundCloud id", "sc:1234567890", welcome.queue!!.tracks[2].id)

        val empty = HubTogetherCodec.decode(File(fixtures, "valid/together.welcome-empty-room.json").readText()) as HubFrame.Welcome
        assertNull(empty.state)
        assertNull(empty.queue)
    }

    @Test
    fun invalidFixturesAreRejected() {
        val files = together("invalid")
        assertTrue("invalid fixtures found", files.isNotEmpty())
        for (file in files) {
            val text = file.readText()
            assertNull(file.name, HubTogetherCodec.decodeClient(text))
            assertNull(file.name, HubTogetherCodec.decode(text))
        }
    }

    @Test
    fun encoderRefusesWhatTheHubWouldReject() {
        // 0 is not in the room alphabet (together.bad-room.json).
        val failure = runCatching { HubTogetherCodec.encode(HubClientFrame.Join("K7QX20", "Shizu")) }
        assertTrue(failure.isFailure)
        assertEquals("Guest", HubTogetherCodec.cleanName(" <\u0007> "))
    }
}
