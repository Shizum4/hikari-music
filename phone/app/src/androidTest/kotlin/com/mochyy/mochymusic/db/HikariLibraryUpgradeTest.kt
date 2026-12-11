package com.mochyy.mochymusic.db

import android.content.Context
import android.content.ContextWrapper
import android.database.sqlite.SQLiteDatabase
import androidx.room.Room
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.File
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class HikariLibraryUpgradeTest {
    @get:Rule val temporary = TemporaryFolder()

    @Test
    fun migratesAlbumMappingsWithReservedColumnNames() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val source = temporary.newFile("song.db")
        SQLiteDatabase.openOrCreateDatabase(source, null).use { db ->
            db.execSQL("CREATE TABLE song (id TEXT, title TEXT, duration INTEGER, liked INTEGER, totalPlayTime INTEGER)")
            db.execSQL("CREATE TABLE album (id TEXT, title TEXT, songCount INTEGER, duration INTEGER, lastUpdateTime INTEGER)")
            db.execSQL("CREATE TABLE artist (id TEXT, name TEXT, lastUpdateTime INTEGER)")
            db.execSQL("CREATE TABLE song_album_map (songId TEXT, albumId TEXT, `index` INTEGER)")
            db.execSQL("CREATE TABLE album_artist_map (albumId TEXT, artistId TEXT, `order` INTEGER)")
            db.execSQL("INSERT INTO song VALUES ('track', 'Track', 180, 1, 0)")
            db.execSQL("INSERT INTO album VALUES ('album', 'Album', 1, 180, 0)")
            db.execSQL("INSERT INTO artist VALUES ('artist', 'Artist', 0)")
            db.execSQL("INSERT INTO song_album_map VALUES ('track', 'album', 7)")
            db.execSQL("INSERT INTO album_artist_map VALUES ('album', 'artist', 2)")
        }
        val original = source.readBytes()
        val migrationContext = object : ContextWrapper(context) {
            override fun getDatabasePath(name: String): File =
                if (name == "song.db") source else super.getDatabasePath(name)
        }
        val room = Room.inMemoryDatabaseBuilder(context, InternalDatabase::class.java)
            .addCallback(HikariLibraryUpgrade(migrationContext))
            .allowMainThreadQueries()
            .build()
        try {
            val db = room.openHelper.writableDatabase
            db.query("SELECT `index` FROM song_album_map WHERE songId = 'track' AND albumId = 'album'").use {
                assertTrue(it.moveToFirst())
                assertEquals(7, it.getInt(0))
            }
            db.query("SELECT `order` FROM album_artist_map WHERE albumId = 'album' AND artistId = 'artist'").use {
                assertTrue(it.moveToFirst())
                assertEquals(2, it.getInt(0))
            }
        } finally {
            room.close()
        }
        assertArrayEquals(original, source.readBytes())
    }
}
