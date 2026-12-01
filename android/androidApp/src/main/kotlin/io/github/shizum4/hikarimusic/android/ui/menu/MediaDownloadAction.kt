@file:OptIn(ExperimentalMaterial3ExpressiveApi::class)

package io.github.shizum4.hikarimusic.android.ui.menu

import android.widget.Toast
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.lifecycleScope
import io.github.shizum4.hikarimusic.android.playback.SongDownloadManager
import io.github.shizum4.hikarimusic.android.ui.download.rememberDownloadPermissionGate
import io.github.shizum4.hikarimusic.shared.api.playlistSongs
import io.github.shizum4.hikarimusic.shared.db.MusicDatabase
import io.github.shizum4.hikarimusic.shared.settings.Settings
import io.github.shizum4.hikarimusic.shared.db.loadAndCachePlaylist
import io.github.shizum4.hikarimusic.shared.generated.resources.download_priority_feedback
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.cancel
import io.github.shizum4.hikarimusic.shared.generated.resources.home_load_item_failed
import io.github.shizum4.hikarimusic.shared.generated.resources.remove
import io.github.shizum4.hikarimusic.shared.generated.resources.removed_downloads
import io.github.shizum4.hikarimusic.shared.generated.resources.stored_remove_selected_message
import io.github.shizum4.hikarimusic.shared.generated.resources.stored_remove_selected_title
import io.github.shizum4.hikarimusic.shared.model.AlbumItem
import io.github.shizum4.hikarimusic.shared.model.PlaylistItem
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.model.YTItem
import io.github.shizum4.hikarimusic.shared.state.GlobalYouTubeRepository
import io.github.shizum4.hikarimusic.shared.ui.components.AlertDialog
import io.github.shizum4.hikarimusic.shared.ui.components.PopupContent
import io.github.shizum4.hikarimusic.shared.ui.menu.loadMediaItemSongs
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import org.jetbrains.compose.resources.getPluralString
import org.jetbrains.compose.resources.getString
import org.jetbrains.compose.resources.pluralStringResource
import org.jetbrains.compose.resources.stringResource
import org.koin.compose.koinInject

internal class MediaDownloadAction(
    val isDownloaded: Boolean,
    val invoke: () -> Unit,
    val isConfirming: () -> Boolean,
    val isDownloading: () -> Boolean,
    val confirmationDialog: @Composable (onConfirmed: () -> Unit) -> Unit,
)

@Composable
internal fun rememberMediaDownloadAction(
    item: YTItem,
    onDismiss: () -> Unit,
    onDownload: (() -> Unit)? = null,
    loadSongs: suspend () -> List<SongItem> = { loadMediaItemSongs(item) },
): MediaDownloadAction {
    val context = LocalContext.current
    val scope = LocalLifecycleOwner.current.lifecycleScope
    val database: MusicDatabase = koinInject()
    val downloadManager: SongDownloadManager = koinInject()
    val requireDownloadNotifications = rememberDownloadPermissionGate()
    var refreshKey by remember { mutableIntStateOf(0) }

    val profile = Settings.shared.currentProfileId
    val allDownloaded by remember(item.id, profile, refreshKey) {
        when (item) {
            is SongItem -> {
                database.dao().hikariDownloadedIds(profile).map { item.id in it }
            }

            is PlaylistItem -> {
                if (item.id.startsWith("auto:") && item.id != "auto:uploaded") {
                    combine(
                        flow { emit(loadSongs().mapTo(mutableSetOf()) { it.id }) },
                        database.dao().hikariDownloadedIds(profile),
                    ) { ids, downloaded ->
                        areAllSongsDownloaded(ids, downloaded.toSet())
                    }
                } else {
                    database.dao().isPlaylistDownloaded(item.id.removePrefix("VL"))
                }
            }

            is AlbumItem -> {
                database.dao().isAlbumDownloaded(item.id)
            }

            else -> {
                flowOf(false)
            }
        }
    }.collectAsState(initial = false)
    var preparingRemoval by remember(item.id) { mutableStateOf(false) }
    var awaitingPermission by remember(item.id) { mutableStateOf(false) }
    var pendingRemovalIds by remember(item.id) { mutableStateOf<Set<String>?>(null) }
    var isDownloadingState by remember(item.id) { mutableStateOf(false) }

    fun remove(ids: Set<String>) {
        if (item is PlaylistItem) downloadManager.stopTrackingPlaylist(item.id)
        scope.launch {
            val removed =
                removeMediaDownloads(ids) { id ->
                    downloadManager.removeDownload(id, profile)
                }
            Toast
                .makeText(
                    context,
                    getPluralString(Res.plurals.removed_downloads, removed, removed),
                    Toast.LENGTH_SHORT,
                ).show()
            refreshKey++
        }
    }

    return MediaDownloadAction(
        isDownloaded = allDownloaded,
        invoke = {
            if (allDownloaded) {
                if (item is SongItem) {
                    remove(setOf(item.id))
                } else {
                    preparingRemoval = true
                    scope.launch {
                        try {
                            pendingRemovalIds =
                                when {
                                    item is PlaylistItem && !item.id.startsWith("auto:") -> {
                                        database.dao().playlistDownloadIds(item.id.removePrefix("VL")).toSet()
                                    }

                                    item is AlbumItem -> {
                                        database.dao().albumDownloadIds(item.id).toSet()
                                    }

                                    else -> {
                                        loadSongs().mapTo(mutableSetOf()) { it.id } intersect
                                            database
                                                .dao()
                                                .hikariDownloadedIds(profile)
                                                .first()
                                                .toSet()
                                    }
                                }
                        } catch (error: CancellationException) {
                            throw error
                        } catch (_: Exception) {
                            Toast.makeText(context, getString(Res.string.home_load_item_failed, item.title), Toast.LENGTH_SHORT).show()
                        } finally {
                            preparingRemoval = false
                        }
                    }
                }
            } else {
                awaitingPermission = true
                var requestingPermission = true
                requireDownloadNotifications {
                    if (onDownload != null) {
                        onDownload()
                    } else {
                        isDownloadingState = true
                        scope.launch {
                            try {
                                val songs =
                                    if (item is PlaylistItem && !item.isLocal && !item.id.startsWith("auto:")) {
                                        database.loadAndCachePlaylist(GlobalYouTubeRepository.instance, item.id).playlistSongs()
                                    } else {
                                        loadSongs()
                                    }
                                val queued = downloadManager.downloadAll(
                                    songs, profile, inDisplayOrder = item !is SongItem, prioritize = item is SongItem,
                                )
                                if (item is SongItem && queued > 0) {
                                    Toast.makeText(context, getString(Res.string.download_priority_feedback, item.title), Toast.LENGTH_SHORT).show()
                                }
                                if (item is PlaylistItem) downloadManager.trackPlaylist(item.id)
                                refreshKey++
                            } catch (error: CancellationException) {
                                throw error
                            } catch (_: Exception) {
                                Toast.makeText(context, getString(Res.string.home_load_item_failed, item.title), Toast.LENGTH_SHORT).show()
                            } finally {
                                isDownloadingState = false
                            }
                        }
                    }
                    awaitingPermission = false
                    if (!requestingPermission) onDismiss()
                }
                requestingPermission = false
            }
        },
        isConfirming = { preparingRemoval || awaitingPermission || pendingRemovalIds != null },
        isDownloading = { isDownloadingState },
        confirmationDialog = { onConfirmed ->
            PopupContent(pendingRemovalIds) { ids ->
                AlertDialog(
                    onDismissRequest = { pendingRemovalIds = null },
                    title = { Text(pluralStringResource(Res.plurals.stored_remove_selected_title, ids.size, ids.size)) },
                    text = { Text(stringResource(Res.string.stored_remove_selected_message)) },
                    confirmButton = {
                        TextButton(
                            onClick = {
                                pendingRemovalIds = null
                                remove(ids)
                                onConfirmed()
                            },
                            shapes = ButtonDefaults.shapes(),
                        ) { Text(stringResource(Res.string.remove)) }
                    },
                    dismissButton = {
                        TextButton(
                            onClick = { pendingRemovalIds = null },
                            shapes = ButtonDefaults.shapes(),
                        ) { Text(stringResource(Res.string.cancel)) }
                    },
                )
            }
        },
    )
}

internal fun areAllSongsDownloaded(
    songIds: Set<String>,
    downloadedIds: Set<String>,
): Boolean = songIds.isNotEmpty() && downloadedIds.containsAll(songIds)

internal suspend fun removeMediaDownloads(
    songIds: Set<String>,
    removeDownload: suspend (String) -> Boolean,
): Int = songIds.count { removeDownload(it) }
