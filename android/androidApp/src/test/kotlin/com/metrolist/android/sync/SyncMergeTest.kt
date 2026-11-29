package com.metrolist.android.sync

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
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
}
