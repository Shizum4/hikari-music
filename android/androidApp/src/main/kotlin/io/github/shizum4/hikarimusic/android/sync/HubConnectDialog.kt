package io.github.shizum4.hikarimusic.android.sync

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_connect_move_to
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_connect_reconnect
import io.github.shizum4.hikarimusic.shared.generated.resources.hikari_connect_separate
import org.jetbrains.compose.resources.stringResource

@Composable
internal fun HubConnectDialog(connect: HubConnect, dismiss: () -> Unit) {
    val state by connect.state.collectAsStateWithLifecycle()
    val targets = state.devices.filter { device ->
        device.canPlay && if (state.separate) !connect.isHere(device.id) else device.id != state.active
    }
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text("Hikari Connect") },
        text = {
            LazyColumn(Modifier.heightIn(max = 480.dp)) {
                if (!state.online) item { Text("Connect to your PC in Settings → Sync with your PC.") }
                items(targets, key = { it.id }) { device ->
                    val name = if (connect.isHere(device.id)) "This device" else device.name
                    TextButton(
                        onClick = { connect.transfer(device.id) },
                        enabled = if (state.separate) state.hasLocalTrack else state.track != null || state.active != null,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(stringResource(Res.string.hikari_connect_move_to, name))
                    }
                }
                if (state.online) {
                    item {
                        TextButton(onClick = connect::toggleSeparate, modifier = Modifier.fillMaxWidth()) {
                            Text(stringResource(if (state.separate) Res.string.hikari_connect_reconnect else Res.string.hikari_connect_separate))
                        }
                    }
                }
                state.error?.let { error -> item { Text(error) } }
            }
        },
        confirmButton = { TextButton(onClick = dismiss) { Text("Done") } },
    )
}
