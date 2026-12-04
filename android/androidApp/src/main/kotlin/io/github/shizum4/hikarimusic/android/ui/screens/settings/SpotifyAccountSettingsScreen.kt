package io.github.shizum4.hikarimusic.android.ui.screens.settings

import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import io.github.shizum4.hikarimusic.android.spotify.SpotifyPlayback
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_account_cancel
import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_account_connecting
import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_account_overview
import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_account_sign_in
import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_account_sign_out
import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_account_title
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import org.jetbrains.compose.resources.stringResource
import org.koin.compose.koinInject

@Composable
internal fun SpotifyAccountSettingsScreen(onBack: () -> Unit) {
    val spotify: SpotifyPlayback = koinInject()
    val scope = rememberCoroutineScope()
    var connected by remember { mutableStateOf(spotify.configured) }
    var pending by remember { mutableStateOf<Job?>(null) }
    var status by remember { mutableStateOf<String?>(null) }

    SettingsSubScreen(title = stringResource(Res.string.spotify_account_title), onNavigateBack = onBack) {
        SettingsSubScreenGroup(description = stringResource(Res.string.spotify_account_overview)) {
            if (pending != null) {
                Text(stringResource(Res.string.spotify_account_connecting), Modifier.padding(horizontal = 16.dp))
                TextButton(onClick = { pending?.cancel() }) {
                    Text(stringResource(Res.string.spotify_account_cancel))
                }
            } else {
                TextButton(onClick = {
                    pending = scope.launch {
                        status = null
                        try {
                            if (connected) spotify.disconnect() else status = spotify.connectAccount()
                        } catch (cancelled: CancellationException) {
                            throw cancelled
                        } catch (error: Exception) {
                            status = error.message
                        } finally {
                            connected = spotify.configured
                            pending = null
                        }
                    }
                }) {
                    Text(stringResource(if (connected) Res.string.spotify_account_sign_out else Res.string.spotify_account_sign_in))
                }
            }
            status?.let { Text(it, Modifier.padding(horizontal = 16.dp)) }
        }
    }
}
