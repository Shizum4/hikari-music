/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.android.ui.screens.settings

import android.os.Build
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.ExperimentalMaterial3Api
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
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.download_location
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
import kotlinx.coroutines.launch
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

    SettingsSubScreenItemRow(
        item = SettingsSubScreenItem(
            title = stringResource(Res.string.download_location),
            description = audioCacheManager.downloadDirectoryLabel("Music/Hikari"),
        ),
        isFirst = false,
        isLast = false,
    )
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
