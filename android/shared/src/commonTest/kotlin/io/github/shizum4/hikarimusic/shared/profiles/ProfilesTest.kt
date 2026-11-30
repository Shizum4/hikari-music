package io.github.shizum4.hikarimusic.shared.profiles

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class ProfilesTest {
    @Test
    fun firstRunCreatesOneDefaultProfileAndPicksIt() {
        val (list, current) = Profiles.normalized("", "", "You") { "a" }!!
        assertEquals(listOf(Profile("a", "You")), list)
        assertEquals("a", current)
    }

    @Test
    fun storedProfilesRoundTripAndAStaleCurrentIdFallsBackToTheFirst() {
        val stored = listOf(Profile("a", "Shizu", "profiles/a.jpg"), Profile("b", "Guest"))
        val text = Profiles.encode(stored)
        assertEquals(stored to "b", Profiles.normalized(text, "b", "You") { error("no new profile") })
        assertEquals(stored to "a", Profiles.normalized(text, "gone", "You") { error("no new profile") })
    }

    @Test
    fun unreadableStorageIsNeverReplaced() {
        assertNull(Profiles.normalized("{not json", "a", "You") { "x" })
    }
}
