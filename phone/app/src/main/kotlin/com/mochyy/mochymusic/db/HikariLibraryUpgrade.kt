package com.mochyy.mochymusic.db

import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.sqlite.SQLiteDatabase
import android.util.AtomicFile
import androidx.datastore.preferences.core.PreferencesFileSerializer
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.room.RoomDatabase
import androidx.sqlite.db.SupportSQLiteDatabase
import com.mochyy.mochymusic.db.entities.EditedArtist
import java.io.File
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import timber.log.Timber

internal class HikariLibraryUpgrade(private val context: Context) : RoomDatabase.Callback() {
    override fun onOpen(db: SupportSQLiteDatabase) {
        val marker = context.getSharedPreferences("hikari_upgrade", Context.MODE_PRIVATE)
        if (marker.getBoolean("legacyLikesRecovered", false) || !context.getDatabasePath("song.db").isFile) return
        try {
            val blob = File(context.noBackupFilesDir, "settings-blobs/likedSongsJson")
            val settings = File(context.filesDir, "datastore/settings.preferences_pb")
            val savedLikes = when {
                blob.isFile || File(blob.path + ".bak").isFile ->
                    AtomicFile(blob).openRead().bufferedReader().use { it.readText() }
                settings.isFile -> settings.inputStream().use { input ->
                    runBlocking { PreferencesFileSerializer.readFrom(input)[stringPreferencesKey("likedSongsJson")] }
                }
                else -> null
            }
            if (savedLikes != null) {
                val songs = JSONArray(savedLikes)
                val savedAt = maxOf(blob.lastModified(), settings.lastModified()).takeIf { it > 0 }
                    ?: System.currentTimeMillis()
                db.beginTransaction()
                try {
                    for (index in 0 until songs.length()) {
                        restoreLike(db, songs.getJSONObject(index), savedAt - index)
                    }
                    db.setTransactionSuccessful()
                } finally {
                    db.endTransaction()
                }
            }
            marker.edit().putBoolean("legacyLikesRecovered", true).commit()
        } catch (e: Exception) {
            Timber.e(e, "Could not recover Hikari's saved likes")
        }
    }

    private fun restoreLike(db: SupportSQLiteDatabase, song: JSONObject, likedAt: Long) {
        val id = song.getString("id")
        if (id.isBlank()) return
        val inserted = db.insert("song", SQLiteDatabase.CONFLICT_IGNORE, ContentValues().apply {
            put("id", id)
            put("title", song.getString("title"))
            put("duration", song.optInt("duration", -1))
            put("thumbnailUrl", song.optionalText("thumbnail"))
            put("albumId", song.optJSONObject("album")?.optionalText("id"))
            put("albumName", song.optJSONObject("album")?.optionalText("name"))
            put("explicit", song.optBoolean("isExplicit"))
            put("isLocal", song.optBoolean("isLocal"))
            put("isUploaded", song.optBoolean("isUploaded"))
            put("liked", true)
            put("likedDate", likedAt)
            put("totalPlayTime", 0)
        })
        if (inserted == -1L) {
            db.execSQL("UPDATE song SET liked = 1, likedDate = ? WHERE id = ? AND liked = 0", arrayOf(likedAt, id))
            return
        }
        val artists = song.optJSONArray("artists") ?: return
        for (index in 0 until artists.length()) {
            val artist = artists.getJSONObject(index)
            val name = artist.getString("name")
            val artistId = artist.optionalText("id")?.takeIf { it.isNotBlank() } ?: "hikari-artist:$name"
            db.insert("artist", SQLiteDatabase.CONFLICT_IGNORE, ContentValues().apply {
                put("id", artistId)
                put("name", name)
                put("thumbnailUrl", artist.optionalText("thumbnail"))
                put("lastUpdateTime", likedAt)
            })
            db.insert("song_artist_map", SQLiteDatabase.CONFLICT_IGNORE, ContentValues().apply {
                put("songId", id)
                put("artistId", artistId)
                put("position", index)
            })
        }
    }

    private fun JSONObject.optionalText(key: String): String? = if (isNull(key)) null else getString(key)

    override fun onCreate(db: SupportSQLiteDatabase) {
        val oldLibrary = context.getDatabasePath("song.db")
        if (!oldLibrary.isFile) return

        // Room creates the destination and runs this callback in the same transaction.
        // A failed copy rolls back the creation, so a later launch can retry it.
        SQLiteDatabase.openDatabase(
            oldLibrary.path, null, SQLiteDatabase.OPEN_READONLY, { error("Cannot read the Hikari library") },
        ).use { source ->
            for (table in tablesInDependencyOrder) {
                val sourceColumns = source.rawQuery("PRAGMA table_info(`$table`)", null).use { it.columnNamesFromPragma() }
                if (sourceColumns.isEmpty()) continue
                val preservedFields = db.query("PRAGMA table_info(`$table`)").use { it.columnNamesFromPragma() }
                    .filter { it in sourceColumns && it !in deferredFields[table].orEmpty() }
                val projection = preservedFields.joinToString { "`$it`" }
                if (preservedFields.isEmpty()) continue
                val parameters = preservedFields.joinToString { "?" }
                db.compileStatement("INSERT INTO `$table` ($projection) VALUES ($parameters)").use { statement ->
                    source.rawQuery("SELECT $projection FROM `$table`", null).use { rows ->
                        while (rows.moveToNext()) {
                            for (column in preservedFields.indices) {
                                val parameter = column + 1
                                when (rows.getType(column)) {
                                    Cursor.FIELD_TYPE_NULL -> statement.bindNull(parameter)
                                    Cursor.FIELD_TYPE_INTEGER -> statement.bindLong(parameter, rows.getLong(column))
                                    Cursor.FIELD_TYPE_FLOAT -> statement.bindDouble(parameter, rows.getDouble(column))
                                    Cursor.FIELD_TYPE_STRING -> statement.bindString(parameter, rows.getString(column))
                                    Cursor.FIELD_TYPE_BLOB -> statement.bindBlob(parameter, rows.getBlob(column))
                                }
                            }
                            check(statement.executeInsert() != -1L) { "Could not migrate Hikari library table $table" }
                        }
                    }
                }
            }
            copySongEdits(source, db)
        }
    }

    private fun copySongEdits(source: SQLiteDatabase, target: SupportSQLiteDatabase) {
        val columns = source.rawQuery("PRAGMA table_info(song)", null).use { it.columnNamesFromPragma() }
        val title = "customTitle".takeIf(columns::contains) ?: "NULL"
        val artist = "customArtist".takeIf(columns::contains) ?: "NULL"
        if ("id" !in columns || (title == "NULL" && artist == "NULL")) return
        source.rawQuery(
            "SELECT id, $title, $artist FROM song WHERE $title IS NOT NULL OR $artist IS NOT NULL", null,
        ).use { rows ->
            while (rows.moveToNext()) {
                val id = rows.getString(0)
                val edit = ContentValues().apply {
                    put("songId", id)
                    put("title", rows.getString(1))
                    rows.getString(2)?.takeIf(String::isNotBlank)?.let { name ->
                        put("artists", EditedArtist.encode(listOf(EditedArtist("hikari-edit:$id", name))))
                    }
                }
                check(target.insert("song_edit", SQLiteDatabase.CONFLICT_ABORT, edit) != -1L)
            }
        }
    }

    private fun Cursor.columnNamesFromPragma(): List<String> = buildList {
        val nameIndex = getColumnIndexOrThrow("name")
        while (moveToNext()) add(getString(nameIndex))
    }

    private companion object {
        val tablesInDependencyOrder = listOf(
            "song", "artist", "album", "playlist", "song_artist_map", "song_album_map",
            "album_artist_map", "playlist_song_map", "search_history", "format", "lyrics",
            "event", "related_song_map", "set_video_id", "playCount", "recognition_history",
        )
        val deferredFields = mapOf(
            // The old download flag refers to files managed by a different download index.
            "song" to setOf("isDownloaded"),
            // Legacy linked playlists are imported as a snapshot. Enable sync only after re-linking.
            "playlist" to setOf("isAutoSync"),
        )
    }
}
