package io.github.shizum4.hikarimusic.shared.db

import androidx.sqlite.driver.AndroidSQLiteDriver
import androidx.sqlite.execSQL
import io.github.shizum4.hikarimusic.shared.db.entities.CachedAudioEntity
import io.github.shizum4.hikarimusic.shared.db.entities.HistorySnapshot
import io.github.shizum4.hikarimusic.shared.db.entities.KIND_DOWNLOAD
import io.github.shizum4.hikarimusic.shared.profiles.ProfileLibrary
import io.github.shizum4.hikarimusic.shared.profiles.ProfileSettings
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import kotlin.test.assertEquals
import kotlin.test.assertFalse

@RunWith(RobolectricTestRunner::class)
@Config(manifest = Config.NONE, sdk = [24, 29, 34])
class AndroidDatabaseMigrationTest {
    @Test
    fun profileSwapPreservesHistoryAndPlaylistsWhileProfilesShareOneDownload() =
        runBlocking<Unit> {
            val context = RuntimeEnvironment.getApplication()
            val file = context.getDatabasePath("song.db")
            context.deleteDatabase("song.db")
            file.parentFile?.mkdirs()
            createHistoricalLibrary(file.absolutePath, 68, AndroidSQLiteDriver())
            val database = getDatabaseBuilder(context).build()
            val dao = database.dao()
            try {
                val outgoing = ProfileSettings(likedSongIds = "song", unlikeAction = "keep")
                ProfileLibrary.claim(database, "first")
                dao.hold("first", listOf("song"), 1)
                // the Library is virtual: a held song is listed before its file lands
                assertEquals(listOf("song"), dao.hikariLibrarySongs("first").first().map { it.id })
                dao.upsert(
                    CachedAudioEntity(
                        songId = "song",
                        title = "Keep my music",
                        artist = "Artist",
                        filePath = "content://media/test",
                        fileSize = 1,
                        cachedAt = 1,
                        lastAccessedAt = 1,
                        cacheLocation = "SHARED_MEDIA",
                        kind = KIND_DOWNLOAD,
                    ),
                )
                val snapshot = HistorySnapshot(dao.allEvents().single().id, "Original title", "Artist", null, null, null)
                dao.insert(snapshot)
                assertEquals(listOf("song"), dao.hikariDownloadedIds("first").first())
                assertEquals(emptyList(), dao.hikariDownloadedIds("second").first())

                ProfileLibrary.swap(database, "first", "second", outgoing)
                assertEquals("second", ProfileLibrary.owner(database))
                assertEquals(ProfileSettings(), ProfileLibrary.pendingSettings(database))
                assertEquals(emptyList(), dao.playlistSongs("playlist").first())
                assertEquals(emptyList(), dao.allEvents())
                assertEquals(emptyList(), dao.allHistorySnapshots())
                dao.hold("second", listOf("song"), 2)
                assertEquals(2, dao.liveHolderCount("song"))
                dao.tombstoneDownload("second", "song", 3)
                assertEquals(1, dao.liveHolderCount("song"))

                ProfileLibrary.swap(database, "second", "first", ProfileSettings())
                assertEquals(outgoing, ProfileLibrary.pendingSettings(database))
                assertEquals(listOf("song"), dao.playlistSongs("playlist").first().map { it.song.id })
                assertEquals(listOf(snapshot), dao.allHistorySnapshots())
                assertEquals(listOf("song"), dao.hikariDownloadedIds("first").first())
                assertEquals(emptyList(), dao.hikariDownloadedIds("second").first())
                assertEquals(1, dao.cachedAudioByKind(KIND_DOWNLOAD).first().size)
            } finally {
                database.close()
                context.deleteDatabase("song.db")
            }
        }

    @Test
    fun everyExportedSchemaOpensWithoutLosingLibraryData() =
        runBlocking<Unit> {
            val context = RuntimeEnvironment.getApplication()
            val file = context.getDatabasePath("song.db")
            val driver = AndroidSQLiteDriver()
            for (version in DATABASE_VERSION downTo 36) {
                context.deleteDatabase("song.db")
                file.parentFile?.mkdirs()
                createHistoricalLibrary(file.absolutePath, version, driver)
                val database = getDatabaseBuilder(context).build()
                try {
                    assertEquals(
                        "Keep my music",
                        database
                            .dao()
                            .getSongById("song")
                            ?.song
                            ?.title,
                        "version $version",
                    )
                    assertEquals(
                        listOf("song"),
                        database
                            .dao()
                            .playlistSongs("playlist")
                            .first()
                            .map { it.song.id },
                    )
                    assertEquals(1, database.dao().eventCount().first())
                    assertEquals(425, database.dao().cachedLyrics("song")?.offsetMs)
                    assertEquals(version < 66, database.dao().cachedLyrics("song")?.isLegacyProtected)
                    assertEquals(listOf(historicalSpeedDialItem(version)), database.speedDialDao().getAllOnce())
                } finally {
                    database.close()
                }
                driver.open(file.path).use { connection ->
                    connection.prepare("PRAGMA foreign_key_check").use { assertFalse(it.step(), "version $version") }
                    connection.prepare("PRAGMA user_version").use {
                        check(it.step())
                        assertEquals(DATABASE_VERSION.toLong(), it.getLong(0))
                    }
                }
            }
            context.deleteDatabase("song.db")
        }

    @Test
    fun originalHikariTablesKeepRelationsDuringUpgrade() =
        runBlocking<Unit> {
            val context = RuntimeEnvironment.getApplication()
            val file = context.getDatabasePath("song.db")
            context.deleteDatabase("song.db")
            file.parentFile?.mkdirs()
            val driver = AndroidSQLiteDriver()
            createHistoricalLibrary(file.absolutePath, 38, driver)
            driver.open(file.path).use { connection ->
                connection.execSQL("ALTER TABLE speed_dial RENAME TO speed_dial_item")
                connection.execSQL("ALTER TABLE artist ADD COLUMN cachedPageJson TEXT")
                connection.execSQL(
                    "INSERT INTO artist (id, name, lastUpdateTime, cachedPageJson) VALUES ('artist', 'Saved artist', 0, '{}')",
                )
                connection.execSQL("INSERT INTO song_artist_map VALUES ('song', 'artist', 0)")
            }
            val database = getDatabaseBuilder(context).build()
            try {
                assertEquals(
                    listOf("Saved artist"),
                    database
                        .dao()
                        .getSongById("song")
                        ?.artists
                        ?.map { it.name },
                )
                assertEquals(
                    listOf("song"),
                    database
                        .dao()
                        .playlistSongs("playlist")
                        .first()
                        .map { it.song.id },
                )
                assertEquals(1, database.dao().eventCount().first())
                assertEquals(listOf(historicalSpeedDialItem(38)), database.speedDialDao().getAllOnce())
            } finally {
                database.close()
                context.deleteDatabase("song.db")
            }
        }
}
