package io.github.shizum4.hikarimusic.android.ui.player

import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.shizum4.hikarimusic.android.playback.DownloadQueueState
import io.github.shizum4.hikarimusic.android.playback.SongDownloadManager
import io.github.shizum4.hikarimusic.android.ui.menu.rememberMediaDownloadAction
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.action_download
import io.github.shizum4.hikarimusic.shared.generated.resources.download_in_progress
import io.github.shizum4.hikarimusic.shared.generated.resources.remove_download
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.ui.icons.HikariIcons
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import org.jetbrains.compose.resources.stringResource
import org.koin.compose.koinInject

@Composable
internal fun PlayerDownloadButton(song: SongItem) {
    if (song.isLocal || song.isUnavailable) return
    val manager: SongDownloadManager = koinInject()
    val request by remember(manager, song.id) {
        manager.requests.map { requests -> requests.firstOrNull { it.song.id == song.id } }.distinctUntilChanged()
    }.collectAsState(initial = null)
    val action = rememberMediaDownloadAction(song, onDismiss = {})
    val pending = request?.state in setOf(DownloadQueueState.QUEUED, DownloadQueueState.RUNNING)
    val progressDescription = stringResource(Res.string.download_in_progress)
    IconButton(onClick = action.invoke, enabled = !pending) {
        Crossfade(
            targetState = if (action.isDownloaded) 2 else if (pending) 1 else 0,
            label = "download status",
        ) { state ->
            when (state) {
                2 -> Icon(HikariIcons.Outlined.OfflinePin, stringResource(Res.string.remove_download))
                1 -> {
                    val total = request?.totalBytes?.takeIf { it > 0 }
                    val modifier = Modifier.size(22.dp).semantics { contentDescription = progressDescription }
                    if (total == null) {
                        CircularProgressIndicator(progress = { 0f }, modifier = modifier, strokeWidth = 2.dp)
                    } else {
                        val progress by animateFloatAsState(
                            targetValue = ((request?.downloadedBytes ?: 0L).toFloat() / total).coerceIn(0f, 1f),
                            label = "download progress",
                        )
                        CircularProgressIndicator(progress = { progress }, modifier = modifier, strokeWidth = 2.dp)
                    }
                }
                else -> Icon(HikariIcons.Outlined.Download, stringResource(Res.string.action_download))
            }
        }
    }
}
