/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.android.ui.screens.settings

import android.text.format.DateUtils
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.selection.selectable
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import io.github.shizum4.hikarimusic.android.playback.SHIORI_PACKAGE
import io.github.shizum4.hikarimusic.android.playback.hasShiori
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import io.github.shizum4.hikarimusic.android.deviceconnect.AndroidDeviceConnect
import io.github.shizum4.hikarimusic.android.sync.HubSync
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.cancel
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_add_as_new
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_address
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_connect
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_connect_title
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_connected
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_disconnect
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_failed
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_find
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_just_now
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_last_synced
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_never_synced
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_paused_for_spotify
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_paused_for_youtube
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_no_downloads
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_not_connected
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_pick_profile
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_risk
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_sync_now
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_syncing
import io.github.shizum4.hikarimusic.shared.generated.resources.hub_title
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import org.jetbrains.compose.resources.stringResource
import org.koin.compose.koinInject

/**
 * Settings > Sync with your PC: link this profile to a profile on the PC hub (docs/SYNC.md), see
 * whether the last sync worked and when, and sync on demand. Sync only moves the Library's
 * metadata, it never downloads, and the page says so.
 */
@Composable
internal fun SyncSettingsScreen(onNavigateBack: () -> Unit) {
    val context = LocalContext.current
    val shiori = remember(context) { context.packageManager.hasShiori() }
    val sync: HubSync = koinInject()
    val scope = rememberCoroutineScope()
    val status by sync.status.collectAsState()
    val lastSynced by sync.lastSynced.collectAsState()
    val syncing by sync.syncing.collectAsState()
    var address by remember { mutableStateOf<String?>(null) }
    var dialog by remember { mutableStateOf(false) }
    val nearbyFlow = remember(sync) { sync.nearbySettings() }
    val nearby by nearbyFlow.collectAsState(initial = HubSync.NearbySettings("", ""))
    var nearbyEdit by remember { mutableStateOf<HubSync.NearbySettings?>(null) }
    var invalidCode by remember { mutableStateOf(false) }
    var nearbyPermissionDenied by remember { mutableStateOf(false) }
    val nearbyPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        nearbyPermissionDenied = !granted
        if (granted) nearbyEdit = nearby
    }
    LaunchedEffect(status) { address = sync.address() }
    val linked = address != null

    nearbyEdit?.let { pending ->
        AlertDialog(
            onDismissRequest = { nearbyEdit = null },
            title = { Text("Direct library sync") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Use the same pairing code on both devices. Devices on the same network find each other automatically. You can also enter a peer IP address.")
                    TextButton(onClick = {
                        nearbyEdit = pending.copy(code = sync.createNearbyCode())
                        invalidCode = false
                    }) { Text("Generate pairing code") }
                    OutlinedTextField(
                        value = pending.code,
                        onValueChange = { nearbyEdit = pending.copy(code = it); invalidCode = false },
                        label = { Text("Pairing code") },
                        isError = invalidCode,
                        singleLine = true,
                    )
                    OutlinedTextField(
                        value = pending.addresses,
                        onValueChange = { nearbyEdit = pending.copy(addresses = it) },
                        label = { Text("Peer IP addresses, comma separated") },
                        singleLine = true,
                    )
                    if (invalidCode) Text("Enter a pairing code generated by Hikari Music.")
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    scope.launch {
                        if (sync.setNearbySettings(pending.code, pending.addresses)) nearbyEdit = null
                        else invalidCode = true
                    }
                }) { Text("Save") }
            },
            dismissButton = {
                TextButton(onClick = {
                    scope.launch { sync.setNearbySettings("", ""); nearbyEdit = null }
                }) { Text("Turn off") }
                TextButton(onClick = { nearbyEdit = null }) { Text(stringResource(Res.string.cancel)) }
            },
        )
    }

    SettingsSubScreen(
        title = stringResource(Res.string.hub_title),
        onNavigateBack = onNavigateBack,
    ) {
        Column(
            modifier = Modifier.fillMaxWidth().wrapContentWidth(Alignment.CenterHorizontally).widthIn(max = 640.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            if (!linked) SettingsSubScreenItemRow(
                item = SettingsSubScreenItem(
                    title = "Direct library sync",
                    description = when {
                        nearbyPermissionDenied -> "Allow local network access to find paired devices"
                        nearby.code.isEmpty() -> "Share this library with paired devices"
                        lastSynced != null -> "Library exchanged with a paired device"
                        else -> "Waiting for a paired device"
                    },
                    onClick = {
                        invalidCode = false
                        val permission = AndroidDeviceConnect.requiredLocalNetworkPermission()
                        if (permission != null && !AndroidDeviceConnect.canUseLocalNetwork(context)) {
                            nearbyPermission.launch(permission)
                        } else {
                            nearbyPermissionDenied = false
                            nearbyEdit = nearby
                        }
                    },
                ),
                isFirst = true,
                isLast = true,
            )
            if (shiori) {
                SettingsSubScreenItemRow(
                    item = SettingsSubScreenItem(
                        title = "Shiori reading playlists",
                        description = "Assign a reading playlist to a book or manga",
                        onClick = {
                            context.packageManager.getLaunchIntentForPackage(SHIORI_PACKAGE)?.let {
                                context.startActivity(it.putExtra("moe.shiori.reader.OPEN_READING_MUSIC", true))
                            }
                        },
                    ),
                    isFirst = true,
                    isLast = true,
                )
            }
            SettingsSubScreenItemRow(
                item =
                    SettingsSubScreenItem(
                        title =
                            when {
                                linked -> stringResource(Res.string.hub_connected, address.orEmpty())
                                else -> stringResource(Res.string.hub_connect_title)
                            },
                        description =
                            when {
                                !linked -> stringResource(Res.string.hub_not_connected)
                                sync.pausedForSpotify -> stringResource(Res.string.hub_paused_for_spotify)
                                sync.pausedForYouTube -> stringResource(Res.string.hub_paused_for_youtube)
                                !status.isNullOrEmpty() -> stringResource(Res.string.hub_failed, status.orEmpty())
                                lastSynced != null -> {
                                    val at = lastSynced!!
                                    val ago =
                                        when (System.currentTimeMillis() - at < DateUtils.MINUTE_IN_MILLIS) {
                                            true -> stringResource(Res.string.hub_just_now)
                                            false -> DateUtils.getRelativeTimeSpanString(at).toString()
                                        }
                                    stringResource(Res.string.hub_last_synced, ago)
                                }
                                else -> stringResource(Res.string.hub_never_synced)
                            },
                        onClick = { dialog = true },
                    ),
                isFirst = true,
                isLast = !linked,
            )
            if (linked) {
                SettingsSubScreenItemRow(
                    item =
                        SettingsSubScreenItem(
                            title = stringResource(if (syncing) Res.string.hub_syncing else Res.string.hub_sync_now),
                            description = stringResource(Res.string.hub_no_downloads),
                            enabled = !sync.pausedForSpotify && !sync.pausedForYouTube,
                            onClick = { if (!syncing) scope.launch { sync.syncOnce() } },
                        ),
                    isFirst = false,
                    isLast = false,
                )
                SettingsSubScreenItemRow(
                    item =
                        SettingsSubScreenItem(
                            title = stringResource(Res.string.hub_disconnect),
                            onClick = {
                                scope.launch {
                                    sync.disconnect()
                                    address = null
                                }
                            },
                        ),
                    isFirst = false,
                    isLast = true,
                )
            }
        }
    }
    if (dialog) ConnectDialog(sync, address ?: DEFAULT_ADDRESS) { dialog = false }
}

@Composable
private fun ConnectDialog(
    sync: HubSync,
    initial: String,
    onDismiss: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var address by remember { mutableStateOf(initial) }
    var profiles by remember { mutableStateOf<List<HubSync.HubProfile>?>(null) }
    var chosen by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }

    fun work(block: suspend () -> Unit) {
        busy = true
        error = null
        scope.launch {
            try {
                block()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                error = e.message ?: e.javaClass.simpleName
            } finally {
                busy = false
            }
        }
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(Res.string.hub_title)) },
        text = {
            Column {
                Text(stringResource(Res.string.hub_risk))
                OutlinedTextField(
                    value = address,
                    onValueChange = {
                        address = it
                        profiles = null
                    },
                    label = { Text(stringResource(Res.string.hub_address)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                profiles?.let { list ->
                    Text(stringResource(Res.string.hub_pick_profile))
                    (list.map { it.id to it.name } + (null to stringResource(Res.string.hub_add_as_new))).forEach { (id, name) ->
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier.fillMaxWidth().selectable(selected = chosen == id, onClick = { chosen = id }),
                        ) {
                            RadioButton(selected = chosen == id, onClick = { chosen = id })
                            Text(name)
                        }
                    }
                }
                error?.let { Text(it) }
            }
        },
        confirmButton = {
            TextButton(
                enabled = !busy,
                onClick = {
                    val list = profiles
                    if (list == null) {
                        work {
                            val found = sync.probe(address)
                            chosen = found.firstOrNull()?.id
                            profiles = found
                        }
                    } else {
                        work {
                            sync.connect(address, chosen)
                            onDismiss()
                        }
                    }
                },
            ) { Text(stringResource(if (profiles == null) Res.string.hub_find else Res.string.hub_connect)) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(Res.string.cancel)) } },
    )
}

private const val DEFAULT_ADDRESS = "100.116.121.87:8797"
