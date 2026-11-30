/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.android.profiles

import android.content.Context
import androidx.compose.runtime.snapshotFlow
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.NetworkType
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import io.github.shizum4.hikarimusic.android.playback.SongDownloadManager
import io.github.shizum4.hikarimusic.shared.db.MusicDatabase
import io.github.shizum4.hikarimusic.shared.db.entities.toSongItem
import io.github.shizum4.hikarimusic.shared.profiles.ProfileLibrary
import io.github.shizum4.hikarimusic.shared.profiles.ProfileSettings
import io.github.shizum4.hikarimusic.shared.settings.Settings
import io.github.shizum4.hikarimusic.shared.state.SongLikeState
import io.github.shizum4.hikarimusic.shared.storage.DownloadedPlaylists
import io.github.shizum4.hikarimusic.shared.storage.LibraryHolds
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.koin.core.context.GlobalContext
import timber.log.Timber
import java.util.concurrent.TimeUnit

/**
 * The download-first core: keeps the app's live tables owned by the current profile (swapping on a switch),
 * downloads what the profile wants and deletes a file only after an explicit unlike/removal left no profile holding it.
 */
class HikariLibrary(
    private val database: MusicDatabase,
    private val downloads: SongDownloadManager,
) {
    private val mutex = Mutex()
    private val ready = CompletableDeferred<Unit>()
    private val settled = MutableStateFlow("")
    val settledProfile = settled.asStateFlow()

    suspend fun awaitInitialProfile() = ready.await()

    suspend fun syncTrackedPlaylists(): Boolean {
        awaitInitialProfile()
        return downloads.syncTrackedPlaylists()
    }

    fun start(scope: CoroutineScope) {
        scope.launch(Dispatchers.IO) {
            snapshotFlow { Settings.shared.currentProfileId }
                .filter(String::isNotBlank)
                .distinctUntilChanged()
                .collect { id ->
                    guarded("profile switch") {
                        mutex.withLock {
                            settle(id)
                            settled.value = id
                        }
                        ready.complete(Unit)
                    }
                }
        }
        scope.launch(Dispatchers.IO) {
            ready.await()
            downloads.observeTrackedPlaylists(this)
            LibraryHolds.events.collect { (profile, action) ->
                guarded("update download holds") {
                    when (action) {
                        is LibraryHolds.Action.Download -> downloads.downloadAll(action.songs, profile)
                        is LibraryHolds.Action.DownloadPlaylist -> {
                            if (ProfileLibrary.owner(database) == profile) {
                                downloads.downloadAll(DownloadedPlaylists.songs(action.id, database), profile)
                            }
                        }
                        is LibraryHolds.Action.Release -> mutex.withLock {
                            if (ProfileLibrary.owner(database) == profile) release(profile, action.ids)
                        }
                    }
                }
            }
        }
    }

    /** Brings the live tables to [current]: finishes a swap interrupted after its commit, or runs a new one. */
    private suspend fun settle(current: String) {
        applyPendingSettings()
        val owner = ProfileLibrary.owner(database)
        if (owner == null) {
            ProfileLibrary.claim(database, current)
            // Downloads made before profiles existed belong to the first profile.
            val now = System.currentTimeMillis()
            if (database.dao().hikariDownloadRowCount() == 0) database.dao().hold(current, database.dao().downloadedSongIds(), now)
            return
        }
        if (owner == current) return
        // The like store writes asynchronously; let it land in the outgoing profile's keys before they are stashed.
        SongLikeState.awaitPersistence()
        ProfileLibrary.swap(database, owner, current, ProfileSettings.read())
        applyPendingSettings()
        Timber.tag(TAG).i("library swapped %s -> %s", owner, current)
    }

    private suspend fun applyPendingSettings() {
        val pending = ProfileLibrary.pendingSettings(database) ?: return
        pending.apply()
        SongLikeState.refreshFromSettings()
        ProfileLibrary.settingsApplied(database)
    }

    private suspend fun release(profile: String, songIds: List<String>) {
        if (Settings.shared.hikariUnlikeAction == UNLIKE_KEEP) return
        val dao = database.dao()
        songIds.forEach { id ->
            if (SongLikeState.isLiked(id) || dao.heldByActiveCollections(id) || !dao.isHeldBy(profile, id)) return@forEach
            val song = dao.getSongById(id)?.toSongItem() ?: return@forEach
            if (!song.isLocal) downloads.removeDownload(song.id, profile)
        }
    }

    private suspend fun guarded(
        what: String,
        block: suspend () -> Unit,
    ) {
        try {
            block()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Timber.tag(TAG).w(e, "could not %s", what)
        }
    }

    companion object {
        const val UNLIKE_DELETE = "delete"
        const val UNLIKE_KEEP = "keep"
        private const val TAG = "HikariLibrary"
    }
}

/** "Keep in sync" playlists: fetch songs added to them remotely, every few hours (plus at app start, in App). */
class KeepInSyncWorker(
    context: Context,
    parameters: WorkerParameters,
) : CoroutineWorker(context, parameters) {
    override suspend fun doWork(): Result =
        if (GlobalContext.get().get<HikariLibrary>().syncTrackedPlaylists()) Result.success() else Result.retry()

    companion object {
        /** [replace] swaps out a job stored under an older worker class name, which WorkManager can no longer create. */
        fun schedule(
            context: Context,
            replace: Boolean = false,
        ) {
            WorkManager.getInstance(context).enqueueUniquePeriodicWork(
                "hikari-keep-in-sync",
                if (replace) ExistingPeriodicWorkPolicy.CANCEL_AND_REENQUEUE else ExistingPeriodicWorkPolicy.KEEP,
                PeriodicWorkRequestBuilder<KeepInSyncWorker>(6, TimeUnit.HOURS)
                    .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
                    .build(),
            )
        }
    }
}
