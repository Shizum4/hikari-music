// HikariLibrarySaver.kt

package com.mochyy.mochymusic.importer

import android.content.Context
import com.mochyy.mochymusic.backup.CloudBackupManager
import com.mochyy.mochymusic.constants.AppTermsAcceptedKey
import com.mochyy.mochymusic.constants.SetupCompletedKey
import com.mochyy.mochymusic.constants.SpotifyConnectedLibraryKey
import com.mochyy.mochymusic.constants.YouTubeConnectedLibraryKey
import com.mochyy.mochymusic.db.MusicDatabase
import com.mochyy.mochymusic.utils.dataStore
import dagger.hilt.android.qualifiers.ApplicationContext
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import timber.log.Timber
import java.time.Instant
import javax.inject.Inject
import javax.inject.Singleton

/** keeps Documents/Hikari Music/Hikari Music library.csv up to date as the library changes, and puts a copy in Dropbox when that's connected */
@Singleton
class HikariLibrarySaver @Inject constructor(
    @ApplicationContext private val context: Context,
    private val database: MusicDatabase,
    private val importService: MusicImportService,
    private val cloud: CloudBackupManager,
) {
    private val saving = Mutex()
    private var lastCloudAt = 0L

    /** watches likes and playlists for the rest of the app's life; a burst of changes is saved once */
    @OptIn(FlowPreview::class)
    fun start(scope: CoroutineScope) {
        scope.launch(Dispatchers.IO) {
            combine(database.likedSongsByCreateDateAsc(), database.playlistsByNameAsc()) { liked, playlists -> liked.size to playlists.size }
                .debounce(WaitMs)
                .collect { saveNow() }
        }
    }

    /**
     * writes the library file now; [force] also saves an empty library over a full one (a deliberate clean-out),
     * and sends the Dropbox copy even if one went up a moment ago.
     */
    suspend fun saveNow(force: Boolean = false): Boolean = withContext(Dispatchers.IO) {
        saving.withLock {
            try {
                val prefs = context.dataStore.data.first()
                // before setup is done the library is empty or half restored, and would wipe the file it is about to be restored from
                if (prefs[SetupCompletedKey] != true) return@withLock false
                // a restore adding its songs one by one would save a half library again and again
                if (!force && importService.isRunning) return@withLock false
                val (csv, summary) = MochyCsvExporter.build(database)
                val empty = summary.likedSongs == 0 && summary.playlists == 0
                if (empty && !force && HikariLibraryFile.read(context)?.let { HikariLibraryFile.rowCount(it) > 0 } == true) return@withLock false
                val mode = when {
                    prefs[YouTubeConnectedLibraryKey] == true -> "youtube"
                    prefs[SpotifyConnectedLibraryKey] == true -> "spotify"
                    else -> "hikari"
                }
                val meta = linkedMapOf(
                    "format" to "1",
                    "saved at" to Instant.now().toString(),
                    // what setup needs to know, so a reinstall only asks for the name and the photo
                    "onboarding done" to "true",
                    "terms accepted" to (prefs[AppTermsAcceptedKey] ?: 0).toString(),
                    "library mode" to mode,
                )
                val text = HikariLibraryFile.withMeta(csv, meta)
                val written = HikariLibraryFile.write(context, text)
                val now = System.currentTimeMillis()
                if (force || now - lastCloudAt >= CloudEveryMs) {
                    if (cloud.sendLibraryFile(text)) lastCloudAt = now
                }
                written
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Timber.w(e, "Couldn't save the Hikari library file")
                false
            }
        }
    }

    /** brings the Dropbox copy of the library in; its song count, -1 while another import runs, or null when Dropbox has none */
    suspend fun restoreFromCloud(): Int? {
        val text = cloud.fetchLibraryFile() ?: return null
        val parsed = parseImportCsv(text, fallbackPlaylistName = "Imported playlist")
        if (parsed.totalSongs == 0 && parsed.totalPlaylists == 0) return null
        return if (importService.startImport(parsed)) parsed.totalSongs else -1
    }

    private companion object {
        const val WaitMs = 5_000L
        const val CloudEveryMs = 10 * 60_000L
    }
}
