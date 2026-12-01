/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.android.ui.screens.settings

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import io.github.shizum4.hikarimusic.android.playback.AudioCacheManager
import io.github.shizum4.hikarimusic.android.playback.LocalFolderImport
import io.github.shizum4.hikarimusic.android.playback.LyricsSidecar
import io.github.shizum4.hikarimusic.android.profiles.HikariLibrary
import io.github.shizum4.hikarimusic.shared.db.MusicDatabase
import io.github.shizum4.hikarimusic.android.playback.SongDownloadManager
import io.github.shizum4.hikarimusic.shared.generated.resources.download_progress_notifications
import io.github.shizum4.hikarimusic.shared.generated.resources.download_completion_notifications
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.download_location
import io.github.shizum4.hikarimusic.shared.generated.resources.download_location_app
import io.github.shizum4.hikarimusic.shared.generated.resources.download_location_custom
import io.github.shizum4.hikarimusic.shared.generated.resources.download_location_music
import io.github.shizum4.hikarimusic.shared.generated.resources.download_location_invalid
import io.github.shizum4.hikarimusic.shared.generated.resources.download_location_root
import io.github.shizum4.hikarimusic.shared.generated.resources.download_move_action
import io.github.shizum4.hikarimusic.shared.generated.resources.download_move_done
import io.github.shizum4.hikarimusic.shared.generated.resources.download_move_failed
import io.github.shizum4.hikarimusic.shared.generated.resources.download_move_keep
import io.github.shizum4.hikarimusic.shared.generated.resources.download_move_progress
import io.github.shizum4.hikarimusic.shared.generated.resources.download_move_text
import io.github.shizum4.hikarimusic.shared.generated.resources.download_move_title
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_import_music_action
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_import_music_complete
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_import_music_confirm
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_import_music_confirm_title
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_import_music_delete_failed
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_import_music_failed
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_import_music_folder
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_import_music_folder_description
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_lyrics_folder_access
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_lyrics_folder_description
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_lyrics_folder_invalid
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_unlike_action
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_unlike_delete
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_unlike_keep
import io.github.shizum4.hikarimusic.shared.settings.Settings
import io.github.shizum4.hikarimusic.shared.ui.settings.StorageConfirmationDialog
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.launch
import org.jetbrains.compose.resources.getString
import org.jetbrains.compose.resources.pluralStringResource
import org.jetbrains.compose.resources.stringResource
import org.koin.compose.koinInject
import timber.log.Timber

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun HikariDownloadSettings(
    audioCacheManager: AudioCacheManager,
    onImported: suspend () -> Unit,
) {
    val context = LocalContext.current
    val database: MusicDatabase = koinInject()
    val importer = remember(context, database, audioCacheManager) { LocalFolderImport(context, database, audioCacheManager) }
    val scope = rememberCoroutineScope()
    var lyricsFolderGranted by remember { mutableStateOf(LyricsSidecar.hasFolderGrant(context)) }
    val invalidLyricsFolder = stringResource(Res.string.hikari_lyrics_folder_invalid)
    val chooseLyricsFolder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) {
            lyricsFolderGranted = LyricsSidecar.grantFolder(context, uri)
            if (!lyricsFolderGranted) Toast.makeText(context, invalidLyricsFolder, Toast.LENGTH_LONG).show()
        }
    }
    val failed = stringResource(Res.string.hikari_import_music_failed)
    val complete = stringResource(Res.string.hikari_import_music_complete)
    val deleteFailed = stringResource(Res.string.hikari_import_music_delete_failed)
    var pending by remember { mutableStateOf<LocalFolderImport.Plan?>(null) }
    // Moves run in the app scope: leaving Settings must not stop one halfway (each song is moved atomically anyway).
    val appScope: CoroutineScope = koinInject()
    val rootLabel = stringResource(Res.string.download_location_root)
    val invalidDownloadFolder = stringResource(Res.string.download_location_invalid)
    var location by remember { mutableStateOf(Settings.shared.downloadLocation) }
    var folderLabel by remember { mutableStateOf(audioCacheManager.downloadDirectoryLabel(rootLabel)) }
    var moveCount by remember { mutableStateOf(0) }
    var moveProgress by remember { mutableStateOf<Pair<Int, Int>?>(null) }

    fun applyLocation(
        next: String,
        tree: Uri? = null,
    ) {
        if (tree != null) {
            // Never released: songs kept in an earlier custom folder still play from it.
            try {
                context.contentResolver.takePersistableUriPermission(
                    tree,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
                )
            } catch (_: SecurityException) {
                Toast.makeText(context, invalidDownloadFolder, Toast.LENGTH_LONG).show()
                return
            }
            Settings.shared.customDownloadPath = tree.toString()
        }
        Settings.shared.downloadLocation = next
        location = next
        folderLabel = audioCacheManager.downloadDirectoryLabel(rootLabel)
        scope.launch { moveCount = audioCacheManager.downloadsOutsideConfiguredLocation() }
    }

    fun moveDownloads() {
        moveProgress = 0 to moveCount
        moveCount = 0
        appScope.launch(Dispatchers.Main.immediate) {
            val message =
                try {
                    audioCacheManager.migrateDownloadsToConfiguredLocation { moved, total ->
                        withContext(Dispatchers.Main.immediate) { moveProgress = moved to total }
                    }
                    getString(Res.string.download_move_done)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Timber.w(e, "Moving downloads failed")
                    getString(Res.string.download_move_failed)
                } finally {
                    moveProgress = null
                }
            Toast.makeText(context.applicationContext, message, Toast.LENGTH_LONG).show()
        }
    }
    val chooseDownloadFolder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) applyLocation(AudioCacheManager.LOCATION_CUSTOM, uri)
    }
    var busy by remember { mutableStateOf(false) }
    val chooseFolder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) {
            busy = true
            scope.launch {
                try {
                    pending = importer.inspect(uri)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Timber.w(e, "Failed to inspect music folder")
                    Toast.makeText(context, failed, Toast.LENGTH_LONG).show()
                } finally {
                    busy = false
                }
            }
        }
    }

    for ((channel, title) in listOf(
        SongDownloadManager.CHANNEL_ID to Res.string.download_progress_notifications,
        SongDownloadManager.COMPLETION_CHANNEL_ID to Res.string.download_completion_notifications,
    )) {
        SettingsSubScreenItemRow(
            item = SettingsSubScreenItem(
                title = stringResource(title),
                onClick = {
                    context.startActivity(
                        Intent(android.provider.Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
                            .putExtra(android.provider.Settings.EXTRA_APP_PACKAGE, context.packageName)
                            .putExtra(android.provider.Settings.EXTRA_CHANNEL_ID, channel),
                    )
                },
            ),
            isFirst = false,
            isLast = false,
        )
    }
    val progressText =
        moveProgress?.let { (moved, total) -> stringResource(Res.string.download_move_progress, moved, total) }
    SettingsSubScreenItemRow(
        item =
            listChooserSettingsItem(
                title = stringResource(Res.string.download_location),
                description = progressText ?: folderLabel,
                options = listOf(AudioCacheManager.LOCATION_SHARED_MEDIA, AudioCacheManager.LOCATION_INTERNAL, AudioCacheManager.LOCATION_CUSTOM),
                selectedOption = location,
                optionToString = {
                    stringResource(
                        when (it) {
                            AudioCacheManager.LOCATION_SHARED_MEDIA -> Res.string.download_location_music
                            AudioCacheManager.LOCATION_INTERNAL -> Res.string.download_location_app
                            else -> Res.string.download_location_custom
                        },
                    )
                },
                enabled = moveProgress == null,
                onOptionSelected = {
                    // Picking "Choose a folder…" again picks a different folder.
                    if (it == AudioCacheManager.LOCATION_CUSTOM) {
                        chooseDownloadFolder.launch(null)
                    } else if (it != location) {
                        applyLocation(it)
                    }
                },
            ),
        isFirst = false,
        isLast = false,
    )
    if (moveCount > 0) {
        AlertDialog(
            onDismissRequest = { moveCount = 0 },
            title = { Text(stringResource(Res.string.download_move_title)) },
            text = { Text(stringResource(Res.string.download_move_text, moveCount)) },
            confirmButton = { TextButton(onClick = ::moveDownloads) { Text(stringResource(Res.string.download_move_action)) } },
            dismissButton = { TextButton(onClick = { moveCount = 0 }) { Text(stringResource(Res.string.download_move_keep)) } },
        )
    }
    SettingsSubScreenItemRow(
        item = listChooserSettingsItem(
            title = stringResource(Res.string.hikari_unlike_action),
            options = listOf(HikariLibrary.UNLIKE_DELETE, HikariLibrary.UNLIKE_KEEP),
            selectedOption = Settings.shared.hikariUnlikeAction,
            optionToString = {
                stringResource(if (it == HikariLibrary.UNLIKE_KEEP) Res.string.hikari_unlike_keep else Res.string.hikari_unlike_delete)
            },
            onOptionSelected = { Settings.shared.hikariUnlikeAction = it },
        ),
        isFirst = false,
        isLast = false,
    )
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && !lyricsFolderGranted) {
        SettingsSubScreenItemRow(
            item = SettingsSubScreenItem(
                title = stringResource(Res.string.hikari_lyrics_folder_access),
                description = stringResource(Res.string.hikari_lyrics_folder_description),
                onClick = { chooseLyricsFolder.launch(LyricsSidecar.pickerLocation) },
            ),
            isFirst = false,
            isLast = false,
        )
    }
    SettingsSubScreenItemRow(
        item = SettingsSubScreenItem(
            title = stringResource(Res.string.hikari_import_music_folder),
            description = stringResource(Res.string.hikari_import_music_folder_description),
            enabled = !busy,
            onClick = { chooseFolder.launch(null) },
        ),
        isFirst = false,
        isLast = true,
    )

    pending?.let { plan ->
        StorageConfirmationDialog(
            title = stringResource(Res.string.hikari_import_music_confirm_title),
            message = pluralStringResource(Res.plurals.hikari_import_music_confirm, plan.files.size, plan.folder, plan.files.size),
            confirmLabel = stringResource(Res.string.hikari_import_music_action),
            onDismiss = { pending = null },
            onConfirm = {
                pending = null
                busy = true
                val profile = Settings.shared.currentProfileId
                scope.launch {
                    try {
                        val deleted = importer.move(plan, profile)
                        onImported()
                        Toast.makeText(context, if (deleted) complete else deleteFailed, Toast.LENGTH_LONG).show()
                    } catch (e: CancellationException) {
                        throw e
                    } catch (e: Exception) {
                        Timber.w(e, "Failed to move music folder")
                        Toast.makeText(context, failed, Toast.LENGTH_LONG).show()
                    } finally {
                        busy = false
                    }
                }
            },
        )
    }
}
