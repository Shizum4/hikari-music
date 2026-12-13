package com.mochyy.mochymusic.playback

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.net.Uri
import androidx.core.net.toUri
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import timber.log.Timber
import java.io.File
import dagger.hilt.android.qualifiers.ApplicationContext
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

/** Resolves existing Hikari downloads at their original location. */
@Singleton
class HikariLegacyDownloads @Inject constructor(@ApplicationContext private val context: Context) {
    private val available = MutableStateFlow<Set<String>>(emptySet())
    internal val ids = available.asStateFlow()

    private data class Download(val path: String, val size: Long)

    private val downloads: Map<String, Download> by lazy {
        val library = context.getDatabasePath("song.db")
        if (!library.isFile) return@lazy emptyMap()
        runCatching {
            SQLiteDatabase.openDatabase(
                library.path, null, SQLiteDatabase.OPEN_READONLY, { error("Cannot read the Hikari download index") },
            ).use { source ->
                val hasIndex = source.rawQuery(
                    "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'cached_audio'", null,
                ).use { it.moveToFirst() }
                if (!hasIndex) return@use emptyMap()
                source.rawQuery(
                    "SELECT songId, filePath, fileSize FROM cached_audio WHERE kind = 'DOWNLOAD'", null,
                ).use { rows ->
                    buildMap {
                        while (rows.moveToNext()) {
                            val path = rows.getString(1)
                            val size = rows.getLong(2)
                            if (size > 0) {
                                put(rows.getString(0), Download(path, size))
                            }
                        }
                    }
                }
            }
        }.onFailure { Timber.w(it, "Could not read downloads from the previous Hikari library") }
            .getOrDefault(emptyMap())
    }

    internal suspend fun refresh() = withContext(Dispatchers.IO) {
        available.value = downloads.keys.filterTo(mutableSetOf()) { resolve(it) != null }
    }

    internal suspend fun uri(songId: String): Uri? = withContext(Dispatchers.IO) {
        resolve(songId).also { uri ->
            available.update { ids ->
                when {
                    uri == null && songId in ids -> ids - songId
                    uri != null && songId !in ids -> ids + songId
                    else -> ids
                }
            }
        }
    }

    // The playback data-source resolver already runs on a loader thread.
    internal fun validatedUri(songId: String): Uri? =
        if (songId in ids.value) resolve(songId) else null

    private fun resolve(songId: String): Uri? {
        val entry = downloads[songId] ?: return null
        return if (entry.path.startsWith("content://")) {
            val uri = entry.path.toUri()
            runCatching {
                // Checking a removable drive should fail independently if its provider restarts.
                context.contentResolver.acquireUnstableContentProviderClient(uri)?.use { client ->
                    client.openAssetFile(uri, "r")?.use { file ->
                        uri.takeIf { file.length == -1L || file.length == entry.size }
                    }
                }
            }.getOrNull()
        } else {
            val file = File(entry.path)
            if (!file.isAbsolute || !file.isFile || !file.canRead()) return null
            if (file.extension == "legacy") {
                runCatching {
                    val audio = HikariLegacyAudio.open(context.filesDir, file)
                    file.toUri().buildUpon().scheme(HikariLegacyAudio.Scheme).build().takeIf { audio.length == entry.size }
                }.getOrNull()
            } else {
                file.toUri().takeIf { file.length() == entry.size }
            }
        }
    }
}
