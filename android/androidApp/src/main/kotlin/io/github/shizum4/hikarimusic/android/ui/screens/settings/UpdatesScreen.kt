@file:OptIn(ExperimentalMaterial3ExpressiveApi::class)

package io.github.shizum4.hikarimusic.android.ui.screens.settings

import android.Manifest
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.os.Build
import android.provider.Settings
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.FileProvider
import androidx.core.net.toUri
import androidx.lifecycle.compose.LifecycleResumeEffect
import io.github.shizum4.hikarimusic.android.LocalMiniPlayerBottomInset
import io.github.shizum4.hikarimusic.android.update.AppUpdateManager
import io.github.shizum4.hikarimusic.android.update.AppUpdateState
import io.github.shizum4.hikarimusic.android.update.GitHubRelease
import io.github.shizum4.hikarimusic.android.update.UpdateFailure
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.action_download
import io.github.shizum4.hikarimusic.shared.generated.resources.back
import io.github.shizum4.hikarimusic.shared.generated.resources.cancel
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_action_download
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_back
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_cancel
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_file_size_unit_byte
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_file_size_unit_gigabyte
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_file_size_unit_kilobyte
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_file_size_unit_megabyte
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_file_size_unit_terabyte
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_changelog
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_check
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_checking
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_date
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_digest_failed
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_download_failed
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_error
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_install
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_installer_failed
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_installing_description
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_installing_title
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_last_check
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_no_updates
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_pending_title
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_retry
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_size
import io.github.shizum4.hikarimusic.shared.generated.resources.crash_updates_version
import io.github.shizum4.hikarimusic.shared.generated.resources.general
import io.github.shizum4.hikarimusic.shared.generated.resources.settings_notification_access_summary
import io.github.shizum4.hikarimusic.shared.generated.resources.settings_release_overview
import io.github.shizum4.hikarimusic.shared.generated.resources.settings_share_apk_summary
import io.github.shizum4.hikarimusic.shared.generated.resources.update_pending
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_auto_check
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_changelog
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_check
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_checking
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_date
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_digest_failed
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_download_failed
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_error
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_install
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_installer_failed
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_installing_description
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_installing_title
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_last_check
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_no_updates
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_notification_settings
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_notifications
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_pending_title
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_retry
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_share_apk
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_share_apk_error
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_share_app
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_size
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_status_current
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_title
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_version
import io.github.shizum4.hikarimusic.shared.ui.icons.MetrolistIcons
import io.github.shizum4.hikarimusic.shared.ui.settings.LocalSettingsPageHasTopBar
import io.github.shizum4.hikarimusic.shared.ui.settings.settingsPageSubtitle
import io.github.shizum4.hikarimusic.shared.ui.update.UpdateInfo
import io.github.shizum4.hikarimusic.shared.ui.utils.rememberFileSizeFormatter
import io.github.shizum4.hikarimusic.shared.utils.FileSizeUnits
import io.github.shizum4.hikarimusic.shared.utils.formatFileSize
import io.github.shizum4.hikarimusic.shared.settings.Settings as AppSettings
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.jetbrains.compose.resources.getString
import org.jetbrains.compose.resources.stringResource
import java.io.File
import java.text.DateFormat
import java.util.Date

@Composable
fun UpdatesScreen(
    onNavigateBack: () -> Unit,
    onOpenDetails: () -> Unit,
) {
    val context = LocalContext.current
    val state by AppUpdateManager.state.collectAsState()
    val scope = rememberCoroutineScope()
    val shareApkError = stringResource(Res.string.updates_share_apk_error)
    var notificationsAllowed by remember { mutableStateOf(NotificationManagerCompat.from(context).areNotificationsEnabled()) }
    LifecycleResumeEffect(context) {
        notificationsAllowed = NotificationManagerCompat.from(context).areNotificationsEnabled()
        onPauseOrDispose { }
    }
    val notificationPermissionLauncher =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            AppSettings.shared.updateNotifications = granted
            notificationsAllowed = NotificationManagerCompat.from(context).areNotificationsEnabled()
        }

    LaunchedEffect(Unit) {
        if (state is AppUpdateState.Idle) AppUpdateManager.check(context)
    }

    SettingsSubScreen(
        title = stringResource(Res.string.updates_title),
        onNavigateBack = onNavigateBack,
    ) {
        SettingsSubScreenGroup(items = listOf(statusItem(state, onOpenDetails)))

        SettingsSubScreenGroup(
            title = stringResource(Res.string.general),
            items =
                listOf(
                    switchSettingsItem(
                        title = stringResource(Res.string.updates_auto_check),
                        wrapTitle = true,
                        checked = AppSettings.shared.checkForUpdates,
                        onCheckedChange = { AppSettings.shared.checkForUpdates = it },
                    ),
                    switchSettingsItem(
                        title = stringResource(Res.string.updates_notifications),
                        wrapTitle = true,
                        checked = AppSettings.shared.updateNotifications && notificationsAllowed,
                        onCheckedChange = { enabled ->
                            if (enabled && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                                notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
                            } else if (enabled && !notificationsAllowed) {
                                AppSettings.shared.updateNotifications = true
                                context.startActivity(appNotificationSettingsIntent(context))
                            } else {
                                AppSettings.shared.updateNotifications = enabled
                            }
                        },
                    ),
                    SettingsSubScreenItem(
                        title = stringResource(Res.string.updates_notification_settings),
                        onClick = {
                            context.startActivity(appNotificationSettingsIntent(context))
                        },
                        description = stringResource(Res.string.settings_notification_access_summary),
                    ),
                ),
        )

        SettingsSubScreenGroup(
            title = stringResource(Res.string.updates_share_app),
            items =
                listOf(
                    SettingsSubScreenItem(
                        title = stringResource(Res.string.updates_share_apk),
                        icon = MetrolistIcons.Outlined.Share,
                        onClick = {
                            scope.launch {
                                try {
                                    shareInstalledApk(context)
                                } catch (error: CancellationException) {
                                    throw error
                                } catch (_: Exception) {
                                    Toast.makeText(context, shareApkError, Toast.LENGTH_SHORT).show()
                                }
                            }
                        },
                        description = stringResource(Res.string.settings_share_apk_summary),
                    ),
                ),
        )
    }
}

private suspend fun shareInstalledApk(context: Context) {
    val shareTitle = getString(Res.string.updates_share_apk)
    val apkUri =
        withContext(Dispatchers.IO) {
            val sourceApk = File(context.applicationInfo.sourceDir)
            check(sourceApk.isFile) { "Installed APK is unavailable" }
            val directory = File(context.cacheDir, "shared_apks").apply { mkdirs() }
            val now = System.currentTimeMillis()
            directory
                .listFiles()
                ?.filter { it.name.startsWith("hikari-music-") && now - it.lastModified() > APK_SHARE_CACHE_MAX_AGE_MS }
                ?.forEach(File::delete)
            val destination = File.createTempFile("hikari-music-", ".apk", directory)
            try {
                sourceApk.copyTo(destination, overwrite = true)
                FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", destination)
            } catch (error: Exception) {
                destination.delete()
                throw error
            }
        }
    val sendIntent =
        Intent(Intent.ACTION_SEND).apply {
            type = "application/vnd.android.package-archive"
            putExtra(Intent.EXTRA_STREAM, apkUri)
            clipData = ClipData.newUri(context.contentResolver, shareTitle, apkUri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
    context.startActivity(Intent.createChooser(sendIntent, shareTitle))
}

private const val APK_SHARE_CACHE_MAX_AGE_MS = 24 * 60 * 60 * 1000L

@Composable
private fun statusItem(
    state: AppUpdateState,
    onClick: () -> Unit,
): SettingsSubScreenItem {
    val pending = state.release != null
    return SettingsSubScreenItem(
        title = stringResource(Res.string.updates_title),
        description =
            settingsPageSubtitle(
                stringResource(Res.string.settings_release_overview),
                when {
                    pending -> stringResource(Res.string.update_pending)
                    state is AppUpdateState.Checking -> stringResource(Res.string.updates_checking)
                    state is AppUpdateState.Error -> stringResource(Res.string.updates_error)
                    else -> stringResource(Res.string.updates_status_current, AppUpdateManager.currentVersion)
                },
            ),
        icon =
            when {
                pending -> MetrolistIcons.Filled.NewReleases
                state is AppUpdateState.Error -> MetrolistIcons.Filled.Error
                else -> MetrolistIcons.Filled.Verified
            },
        iconTint =
            when {
                pending -> MaterialTheme.colorScheme.tertiary
                state is AppUpdateState.Error -> MaterialTheme.colorScheme.error
                state is AppUpdateState.Checking -> MaterialTheme.colorScheme.onSurfaceVariant
                else -> MaterialTheme.colorScheme.primary
            },
        onClick = onClick,
    )
}

private val AppUpdateState.release: GitHubRelease?
    get() =
        when (this) {
            is AppUpdateState.Available -> release
            is AppUpdateState.Downloading -> release
            is AppUpdateState.Downloaded -> release
            is AppUpdateState.Error -> release
            else -> null
        }

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun UpdateDetailsScreen(
    onNavigateBack: () -> Unit,
    crashRecovery: Boolean = false,
) {
    val fileSizeFormatter =
        if (crashRecovery) {
            val units =
                FileSizeUnits(
                    byte = stringResource(Res.string.crash_file_size_unit_byte),
                    kilobyte = stringResource(Res.string.crash_file_size_unit_kilobyte),
                    megabyte = stringResource(Res.string.crash_file_size_unit_megabyte),
                    gigabyte = stringResource(Res.string.crash_file_size_unit_gigabyte),
                    terabyte = stringResource(Res.string.crash_file_size_unit_terabyte),
                )
            remember(units) { { bytes: Long -> formatFileSize(bytes, units) } }
        } else {
            rememberFileSizeFormatter()
        }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val state by AppUpdateManager.state.collectAsState()
    var installAfterPermission by remember { mutableStateOf<AppUpdateState.Downloaded?>(null) }
    var installerError by remember { mutableStateOf(false) }

    val installPermissionLauncher =
        rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
            val downloaded = installAfterPermission
            installAfterPermission = null
            if (downloaded != null && AppUpdateManager.canInstallPackages(context)) {
                scope.launch { installerError = !AppUpdateManager.install(context, downloaded, crashRecovery) }
            }
        }

    fun install(downloaded: AppUpdateState.Downloaded) {
        installerError = false
        if (AppUpdateManager.canInstallPackages(context)) {
            scope.launch { installerError = !AppUpdateManager.install(context, downloaded, crashRecovery) }
        } else {
            installAfterPermission = downloaded
            val permissionIntent =
                Intent(
                    Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                    "package:${context.packageName}".toUri(),
                )
            installerError = runCatching { installPermissionLauncher.launch(permissionIntent) }.isFailure
            if (installerError) installAfterPermission = null
        }
    }

    val current = state
    val release = current.release
    val installing = current is AppUpdateState.Downloading || (current as? AppUpdateState.Downloaded)?.installing == true
    val title =
        when {
            current is AppUpdateState.Error -> {
                when (current.failure) {
                    UpdateFailure.DIGEST -> {
                        stringResource(
                            if (crashRecovery) Res.string.crash_updates_digest_failed else Res.string.updates_digest_failed,
                        )
                    }

                    UpdateFailure.DOWNLOAD -> {
                        stringResource(
                            if (crashRecovery) Res.string.crash_updates_download_failed else Res.string.updates_download_failed,
                        )
                    }

                    UpdateFailure.CHECK -> {
                        stringResource(if (crashRecovery) Res.string.crash_updates_error else Res.string.updates_error)
                    }
                }
            }

            installing -> {
                stringResource(if (crashRecovery) Res.string.crash_updates_installing_title else Res.string.updates_installing_title)
            }

            release != null -> {
                stringResource(if (crashRecovery) Res.string.crash_updates_pending_title else Res.string.updates_pending_title)
            }

            current is AppUpdateState.Checking -> {
                stringResource(if (crashRecovery) Res.string.crash_updates_checking else Res.string.updates_checking)
            }

            else -> {
                stringResource(if (crashRecovery) Res.string.crash_updates_no_updates else Res.string.updates_no_updates)
            }
        }
    val miniPlayerInset = LocalMiniPlayerBottomInset.current

    Scaffold(
        contentWindowInsets = WindowInsets(0),
        topBar = {
            if (!LocalSettingsPageHasTopBar.current) {
                TopAppBar(
                    title = {},
                    navigationIcon = {
                        IconButton(onClick = onNavigateBack, shapes = IconButtonDefaults.shapes()) {
                            Icon(
                                MetrolistIcons.AutoMirrored.Filled.ArrowBack,
                                contentDescription = stringResource(if (crashRecovery) Res.string.crash_back else Res.string.back),
                            )
                        }
                    },
                    colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.surface),
                )
            }
        },
        bottomBar = {
            val buttonModifier =
                Modifier
                    .fillMaxWidth()
                    .background(MaterialTheme.colorScheme.surface)
                    .padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 16.dp + miniPlayerInset)
                    .heightIn(min = 56.dp)
            when {
                current is AppUpdateState.Downloading -> {
                    OutlinedButton(
                        onClick = AppUpdateManager::cancelDownload,
                        modifier = buttonModifier,
                        shapes = ButtonDefaults.shapes(),
                    ) {
                        Text(stringResource(if (crashRecovery) Res.string.crash_cancel else Res.string.cancel))
                    }
                }

                current is AppUpdateState.Downloaded -> {
                    Button(
                        enabled = !current.installing,
                        onClick = { install(current) },
                        modifier = buttonModifier,
                        shapes = ButtonDefaults.shapes(),
                    ) {
                        Text(stringResource(if (crashRecovery) Res.string.crash_updates_install else Res.string.updates_install))
                    }
                }

                current is AppUpdateState.Available -> {
                    Button(
                        onClick = { scope.launch { AppUpdateManager.download(context, current.release, crashRecovery) } },
                        modifier = buttonModifier,
                        shapes = ButtonDefaults.shapes(),
                    ) {
                        Text(stringResource(if (crashRecovery) Res.string.crash_action_download else Res.string.action_download))
                    }
                }

                current is AppUpdateState.Error -> {
                    Button(
                        onClick = {
                            scope.launch {
                                if (release != null && current.failure == UpdateFailure.DOWNLOAD) {
                                    AppUpdateManager.download(context, release, crashRecovery)
                                } else {
                                    AppUpdateManager.check(context, crashRecovery = crashRecovery)
                                }
                            }
                        },
                        modifier = buttonModifier,
                        shapes = ButtonDefaults.shapes(),
                    ) {
                        Text(stringResource(if (crashRecovery) Res.string.crash_updates_retry else Res.string.updates_retry))
                    }
                }

                else -> {
                    Button(
                        enabled = current !is AppUpdateState.Checking,
                        onClick = { scope.launch { AppUpdateManager.check(context, crashRecovery = crashRecovery) } },
                        modifier = buttonModifier,
                        shapes = ButtonDefaults.shapes(),
                    ) {
                        Text(stringResource(if (crashRecovery) Res.string.crash_updates_check else Res.string.updates_check))
                    }
                }
            }
        },
    ) { paddingValues ->
        PullToRefreshBox(
            isRefreshing = current is AppUpdateState.Checking,
            onRefresh = { scope.launch { AppUpdateManager.check(context, crashRecovery = crashRecovery) } },
            modifier = Modifier.fillMaxSize().padding(paddingValues),
            // The linear progress indicator below already shows the check.
            indicator = {},
        ) {
            Column(
                modifier =
                    Modifier
                        .fillMaxSize()
                        .verticalScroll(rememberScrollState())
                        .padding(horizontal = 16.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Text(title, style = MaterialTheme.typography.headlineLarge)

                if (installing || current is AppUpdateState.Checking) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        if (current is AppUpdateState.Downloading) {
                            LinearWavyProgressIndicator(progress = { current.progress / 100f }, modifier = Modifier.fillMaxWidth())
                        } else {
                            LinearWavyProgressIndicator(modifier = Modifier.fillMaxWidth())
                        }
                        if (installing) {
                            Text(
                                text =
                                    stringResource(
                                        if (crashRecovery) {
                                            Res.string.crash_updates_installing_description
                                        } else {
                                            Res.string.updates_installing_description
                                        },
                                    ),
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                textAlign = TextAlign.Center,
                            )
                        }
                    }
                }

                if (installerError) {
                    Text(
                        text =
                            stringResource(
                                if (crashRecovery) Res.string.crash_updates_installer_failed else Res.string.updates_installer_failed,
                            ),
                        color = MaterialTheme.colorScheme.error,
                    )
                }

                if (release == null) {
                    UpdateInfo(
                        version = AppUpdateManager.currentVersion,
                        versionLabel = stringResource(if (crashRecovery) Res.string.crash_updates_version else Res.string.updates_version),
                        details =
                            listOf(
                                stringResource(if (crashRecovery) Res.string.crash_updates_last_check else Res.string.updates_last_check) to
                                    (
                                        if (crashRecovery) {
                                            (state as? AppUpdateState.UpToDate)?.checkedAt ?: 0L
                                        } else {
                                            AppSettings.shared.lastUpdateCheckTimestamp
                                        }
                                    ).takeIf { it > 0 }
                                        ?.let { DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(it)) }
                                        .orEmpty(),
                            ),
                    )
                } else {
                    UpdateInfo(
                        version = release.version,
                        versionLabel = stringResource(if (crashRecovery) Res.string.crash_updates_version else Res.string.updates_version),
                        details =
                            listOf(
                                stringResource(if (crashRecovery) Res.string.crash_updates_size else Res.string.updates_size) to
                                    fileSizeFormatter(release.apk.size),
                                stringResource(if (crashRecovery) Res.string.crash_updates_date else Res.string.updates_date) to
                                    release.publishedAt.substringBefore('T'),
                            ),
                    )
                    Text(
                        stringResource(if (crashRecovery) Res.string.crash_updates_changelog else Res.string.updates_changelog),
                        style = MaterialTheme.typography.headlineLarge,
                    )
                    Text(release.body)
                }
            }
        }
    }
}

// Per-app notification settings only exist from Android 8; older versions manage them on the app details page.
private fun appNotificationSettingsIntent(context: Context): Intent =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
        Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
    } else {
        Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, "package:${context.packageName}".toUri())
    }
