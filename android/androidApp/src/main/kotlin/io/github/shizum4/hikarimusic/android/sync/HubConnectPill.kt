package io.github.shizum4.hikarimusic.android.sync

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.shizum4.hikarimusic.shared.ui.icons.HikariIcons
import org.koin.compose.koinInject

/** Orange marks "another device is playing", as Shizu asked; white is this phone or no link. */
internal val ConnectRemoteColor = Color(0xFFFF9800)

internal fun HubConnect.ViewState.remotePlayer(connect: HubConnect): HubConnect.Device? =
    devices.firstOrNull { it.id == active }?.takeIf { playing && !separate && !connect.isHere(it.id) }

/** The player's output pill (ArchiveTune's "Speaker" spot): opens Hikari Connect. */
@Composable
internal fun HubConnectPill() {
    val connect: HubConnect = koinInject()
    val state by connect.state.collectAsStateWithLifecycle()
    var open by rememberSaveable { mutableStateOf(false) }
    if (open) HubConnectDialog(connect) { open = false }
    val remote = state.remotePlayer(connect)
    val tint = if (remote != null) ConnectRemoteColor else MaterialTheme.colorScheme.onSurface
    Surface(
        onClick = { open = true },
        shape = CircleShape,
        color = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.10f),
        contentColor = tint,
        modifier = Modifier.height(44.dp),
    ) {
        Row(
            Modifier.padding(horizontal = if (remote != null) 14.dp else 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Icon(HikariIcons.Outlined.Devices, contentDescription = "Hikari Connect", modifier = Modifier.size(20.dp))
            // The name only when another device plays, so the row keeps room for its five buttons.
            if (remote != null) {
                Text(
                    remote.name,
                    style = MaterialTheme.typography.labelLarge,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.widthIn(max = 96.dp),
                )
            }
        }
    }
}
