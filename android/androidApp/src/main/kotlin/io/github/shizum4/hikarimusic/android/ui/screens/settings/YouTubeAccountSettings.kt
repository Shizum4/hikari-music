/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.android.ui.screens.settings

import android.annotation.SuppressLint
import android.webkit.CookieManager
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.RadioButton
import androidx.compose.material3.TextButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import io.github.shizum4.hikarimusic.shared.auth.AuthManager
import io.github.shizum4.hikarimusic.shared.auth.YouTubeAccountImport
import io.github.shizum4.hikarimusic.shared.db.MusicDatabase
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_downloads
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_downloads_desc
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_full
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_full_desc
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_full_cancel
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_full_confirm
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_full_confirm_text
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_full_confirm_title
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_import
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_import_desc
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_import_done
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_import_now
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_importing
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_off
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_off_desc
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_sign_in
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_sign_out
import io.github.shizum4.hikarimusic.shared.generated.resources.ytm_account_title
import io.github.shizum4.hikarimusic.shared.settings.Settings
import io.github.shizum4.hikarimusic.shared.settings.YouTubeAccountMode
import io.github.shizum4.hikarimusic.shared.state.SongLikeState
import io.github.shizum4.hikarimusic.shared.ui.sanitizeDataSyncId
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import org.jetbrains.compose.resources.stringResource
import org.koin.compose.koinInject

/**
 * Settings > YouTube Music account (Shizu 2026-11-30): off, import once, downloads only, or the
 * full account. Only "full" ever writes to Google; the other two keep likes and playlists local.
 */
@Composable
internal fun YouTubeAccountSettingsScreen(onNavigateBack: () -> Unit) {
    val settings = Settings.shared
    val database: MusicDatabase = koinInject()
    val scope = rememberCoroutineScope()
    var mode by remember { mutableStateOf(settings.youTubeAccountMode) }
    var signedIn by remember { mutableStateOf(settings.hasYouTubeAccount) }
    var status by remember { mutableStateOf<String?>(null) }
    var importing by remember { mutableStateOf(false) }
    var login by remember { mutableStateOf(false) }
    var confirmFull by remember { mutableStateOf(false) }
    val importingText = stringResource(Res.string.ytm_account_importing)
    val doneTemplate = stringResource(Res.string.ytm_account_import_done)

    /** Leaving FULL hands the likes list back to this device, so the account's likes stay listed. */
    fun applyMode(next: String) {
        if (next == mode) return
        scope.launch {
            val leavingFull = mode == YouTubeAccountMode.FULL
            val kept = SongLikeState.likedSongsFlow.value
            settings.youTubeAccountMode = next
            if (next == YouTubeAccountMode.OFF && settings.hasYouTubeAccount) YouTubeAccountImport.forget()
            SongLikeState.activateCurrentAccount()
            if (leavingFull) SongLikeState.addLikes(kept, download = false)
            AuthManager().restorePersistedSession()
            mode = next
            signedIn = settings.hasYouTubeAccount
        }
    }

    fun runImport() {
        importing = true
        status = importingText
        scope.launch {
            status =
                try {
                    val result = YouTubeAccountImport(database).run()
                    doneTemplate.format(result.likes, result.playlists, result.albums, result.artists)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    e.message ?: e.javaClass.simpleName
                } finally {
                    importing = false
                    signedIn = settings.hasYouTubeAccount
                }
        }
    }

    SettingsSubScreen(title = stringResource(Res.string.ytm_account_title), onNavigateBack = onNavigateBack) {
        Column(
            modifier = Modifier.fillMaxWidth().wrapContentWidth(Alignment.CenterHorizontally).widthIn(max = 640.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            val modes =
                listOf(
                    Triple(YouTubeAccountMode.OFF, Res.string.ytm_account_off, Res.string.ytm_account_off_desc),
                    Triple(YouTubeAccountMode.IMPORT, Res.string.ytm_account_import, Res.string.ytm_account_import_desc),
                    Triple(YouTubeAccountMode.DOWNLOADS, Res.string.ytm_account_downloads, Res.string.ytm_account_downloads_desc),
                    Triple(YouTubeAccountMode.FULL, Res.string.ytm_account_full, Res.string.ytm_account_full_desc),
                )
            modes.forEachIndexed { index, (id, title, description) ->
                SettingsSubScreenItemRow(
                    item =
                        SettingsSubScreenItem(
                            title = stringResource(title),
                            description = stringResource(description),
                            trailingContent = { RadioButton(selected = mode == id, onClick = null) },
                            wrapTitle = true,
                            // Full pushes every local like to Google (Metrolist's merge), so ask first.
                            onClick = { if (id == YouTubeAccountMode.FULL && mode != id) confirmFull = true else applyMode(id) },
                        ),
                    isFirst = index == 0,
                    isLast = index == modes.lastIndex,
                )
            }
            if (mode != YouTubeAccountMode.OFF) {
                SettingsSubScreenItemRow(
                    item =
                        SettingsSubScreenItem(
                            title = stringResource(if (signedIn) Res.string.ytm_account_sign_out else Res.string.ytm_account_sign_in),
                            description = settings.accountEmail.ifBlank { settings.accountName }.takeIf { signedIn },
                            onClick = {
                                if (signedIn) applyMode(YouTubeAccountMode.OFF) else login = true
                            },
                        ),
                    isFirst = true,
                    isLast = !signedIn,
                )
                if (signedIn) {
                    SettingsSubScreenItemRow(
                        item =
                            SettingsSubScreenItem(
                                title = stringResource(Res.string.ytm_account_import_now),
                                description = status,
                                onClick = { if (!importing) runImport() },
                            ),
                        isFirst = false,
                        isLast = true,
                    )
                }
            }
        }
    }
    if (confirmFull) {
        val likedSongs by SongLikeState.likedSongsFlow.collectAsState()
        AlertDialog(
            onDismissRequest = { confirmFull = false },
            title = { Text(stringResource(Res.string.ytm_account_full_confirm_title)) },
            text = {
                Text(stringResource(Res.string.ytm_account_full_confirm_text, likedSongs.size))
            },
            confirmButton = {
                TextButton(onClick = {
                    confirmFull = false
                    applyMode(YouTubeAccountMode.FULL)
                }) { Text(stringResource(Res.string.ytm_account_full_confirm)) }
            },
            dismissButton = {
                TextButton(onClick = { confirmFull = false }) { Text(stringResource(Res.string.ytm_account_full_cancel)) }
            },
        )
    }
    if (login) {
        YouTubeLoginDialog(onDismiss = { login = false }) {
            login = false
            signedIn = settings.hasYouTubeAccount
            // Import mode exists to read the account once: start it right after signing in.
            if (signedIn && mode == YouTubeAccountMode.IMPORT) runImport()
        }
    }
}

/** Google's own sign-in page in a WebView; the YouTube Music cookie is read once it lands on music.youtube.com. */
@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun YouTubeLoginDialog(
    onDismiss: () -> Unit,
    onSignedIn: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var saving by remember { mutableStateOf(false) }
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.fillMaxSize()) {
            AndroidView(
                factory = { context ->
                    WebView(context).apply {
                        settings.javaScriptEnabled = true
                        settings.domStorageEnabled = true
                        settings.allowFileAccess = false
                        settings.allowContentAccess = false
                        CookieManager.getInstance().setAcceptCookie(true)
                        webViewClient =
                            object : WebViewClient() {
                                override fun onPageFinished(
                                    view: WebView,
                                    url: String,
                                ) {
                                    if (saving || !url.startsWith("https://music.youtube.com")) return
                                    val cookie = CookieManager.getInstance().getCookie(url) ?: return
                                    if ("SAPISID" !in cookie) return
                                    saving = true
                                    view.evaluateJavascript(
                                        "(function(){var c=window.yt&&window.yt.config_||{};" +
                                            "return JSON.stringify([c.VISITOR_DATA||'',c.DATASYNC_ID||'',String(c.SESSION_INDEX||'0')]);})()",
                                    ) { raw ->
                                        val values =
                                            runCatching {
                                                (Json.parseToJsonElement(Json.parseToJsonElement(raw).let { (it as JsonPrimitive).content }) as JsonArray)
                                                    .map { (it as JsonPrimitive).contentOrNull.orEmpty() }
                                            }.getOrDefault(listOf("", "", "0"))
                                        scope.launch {
                                            val ok =
                                                runCatching {
                                                    AuthManager().validateAndSaveCredentials(
                                                        cookie,
                                                        values[0],
                                                        sanitizeDataSyncId(values[1]),
                                                        values[2],
                                                    )
                                                }.getOrDefault(false)
                                            if (ok) onSignedIn() else saving = false
                                        }
                                    }
                                }
                            }
                        loadUrl("https://accounts.google.com/ServiceLogin?continue=https%3A%2F%2Fmusic.youtube.com")
                    }
                },
                onRelease = { it.destroy() },
                modifier = Modifier.fillMaxSize(),
            )
        }
    }
    if (saving) Text("…")
}
