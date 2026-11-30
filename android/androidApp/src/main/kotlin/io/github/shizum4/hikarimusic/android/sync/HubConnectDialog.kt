package io.github.shizum4.hikarimusic.android.sync

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.LaunchedEffect
import kotlinx.coroutines.delay
import android.os.SystemClock
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.shizum4.hikarimusic.shared.ui.icons.HikariIcons

@Composable
internal fun HubConnectDialog(connect: HubConnect, dismiss: () -> Unit) {
    val state by connect.state.collectAsStateWithLifecycle()
    val active = state.devices.firstOrNull { it.id == state.active }
    val remote = active?.takeUnless { connect.isHere(it.id) }
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text("Hikari Connect") },
        text = {
            LazyColumn(Modifier.heightIn(max = 480.dp)) {
                if (!state.online) item { Text("Connect to your PC in Settings → Sync with your PC.") }
                itemsIndexed(state.devices) { _, device ->
                    val name = if (connect.isHere(device.id)) "This device" else device.name
                    val isActive = device.id == state.active
                    TextButton(
                        onClick = { connect.transfer(device.id) },
                        enabled = device.canPlay && !isActive && (state.track != null || active != null),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        val label = when {
                            isActive -> "$name · Active"
                            state.track == null && active == null -> name
                            else -> "Move playback to $name"
                        }
                        Text(label)
                    }
                }
                state.error?.let { error -> item { Text(error) } }
                if (remote != null) {
                    item {
                        Column {
                            Text(state.track?.title.orEmpty())
                            Text("Playing on ${remote.name}")
                            Row(horizontalArrangement = Arrangement.Center, modifier = Modifier.fillMaxWidth()) {
                                IconButton(onClick = { connect.command("previous") }) {
                                    Icon(HikariIcons.Rounded.SkipPrevious, contentDescription = "Previous track")
                                }
                                IconButton(onClick = { connect.command(if (state.playing) "pause" else "play") }) {
                                    Icon(
                                        if (state.playing) HikariIcons.Filled.Pause else HikariIcons.Filled.PlayArrow,
                                        contentDescription = if (state.playing) "Pause" else "Play",
                                    )
                                }
                                IconButton(onClick = { connect.command("next") }) {
                                    Icon(HikariIcons.Rounded.SkipNext, contentDescription = "Next track")
                                }
                            }
                            val length = (state.track?.duration ?: 0L) * 1_000L
                            if (length > 0L) {
                                var now by remember { mutableLongStateOf(SystemClock.elapsedRealtime()) }
                                var seek by remember(state.track?.id) { mutableFloatStateOf(-1f) }
                                LaunchedEffect(state.playing) {
                                    while (state.playing) {
                                        now = SystemClock.elapsedRealtime()
                                        delay(400)
                                    }
                                }
                                val elapsed = if (state.playing) (now - state.receivedAt).coerceAtLeast(0) else 0L
                                Slider(
                                    value = if (seek >= 0f) seek else (state.position + elapsed).coerceIn(0, length).toFloat(),
                                    onValueChange = { seek = it },
                                    onValueChangeFinished = {
                                        connect.command("seek", seek.coerceAtLeast(0f).toLong())
                                        seek = -1f
                                    },
                                    valueRange = 0f..length.toFloat(),
                                )
                            }
                            Text("Volume")
                            var volume by remember(state.volume) { mutableFloatStateOf(state.volume.toFloat()) }
                            Slider(
                                value = volume,
                                onValueChange = { volume = it },
                                onValueChangeFinished = { connect.command("volume", volume.toLong()) },
                                valueRange = 0f..100f,
                            )
                        }
                    }
                    itemsIndexed(state.queue) { index, song ->
                        TextButton(onClick = { connect.command("index", index.toLong()) }, enabled = index != state.index) {
                            Text(song.title)
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = dismiss) { Text("Done") } },
    )
}
