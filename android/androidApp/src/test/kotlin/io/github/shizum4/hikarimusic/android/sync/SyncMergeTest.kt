package io.github.shizum4.hikarimusic.android.sync

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class SyncMergeTest {
    @Test
    fun mergeMatchesTheProtocolFixturesBothWays() {
        val cases = File("../../protocol/fixtures/merge").listFiles { file -> file.extension == "json" }.orEmpty()
        assertTrue("fixtures found", cases.size >= 9)
        for (file in cases) {
            val case = Json.parseToJsonElement(file.readText()).jsonObject
            val local = case.getValue("local").jsonObject
            val remote = case.getValue("remote").jsonObject
            val expected = case.getValue("expected").jsonObject
            assertEquals(file.name, expected, SyncMerge.merge(local, remote))
            assertEquals("${file.name} reversed", expected, SyncMerge.merge(remote, local))
            assertEquals("${file.name} idempotent", expected, SyncMerge.merge(expected, expected))
        }
    }

    @Test
    fun soundCloudSongsMapToProtocolKeysAndBack() {
        val doc = Json.parseToJsonElement(File("../../protocol/fixtures/valid/profile-doc.full.json").readText()).jsonObject
        val items = doc.getValue("playlists").jsonObject.getValue("p1").jsonObject.getValue("items").jsonArray.map { it.jsonObject }
        for (track in items) {
            val song = HubSync.songItem(track)
            assertEquals(track.getValue("source").jsonPrimitive.content == "sc", song.id.startsWith("sc:"))
            // Display fields aside, a track survives phone -> song -> phone unchanged in identity.
            val back = HubSync.track(song)!!
            assertEquals(track["source"], back["source"])
            assertEquals(track["id"], back["id"])
            val key = HubSync.key(song.id)!!
            assertEquals(song.id, HubSync.songId(key))
        }
        assertNull("PC-only keys are not modelled", HubSync.songId("sc:abc"))
        assertNull(HubSync.key("local:42"))
    }

    @Test
    fun upgradeReplayHoldsBackOnlySoundCloudEntries() {
        val doc = Json.parseToJsonElement(File("../../protocol/fixtures/valid/profile-doc.full.json").readText()).jsonObject
        val stripped = HubSync.withoutSoundCloud(doc)
        assertEquals(setOf("yt:dQw4w9WgXcQ", "yt:kJQP7kiw5Fk"), stripped.getValue("likes").jsonObject.getValue("songs").jsonObject.keys)
        assertEquals(setOf("yt:dQw4w9WgXcQ"), stripped.getValue("downloads").jsonObject.keys)
        // A playlist holding an sc: song is replayed whole, an all-YouTube one is not.
        assertEquals(setOf("p2"), stripped.getValue("playlists").jsonObject.keys)
        assertEquals(doc.getValue("history"), stripped.getValue("history"))
        assertEquals(doc.getValue("settings"), stripped.getValue("settings"))
    }
}
