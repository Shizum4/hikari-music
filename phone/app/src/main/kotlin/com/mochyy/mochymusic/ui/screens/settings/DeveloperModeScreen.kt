package com.mochyy.mochymusic.ui.screens.settings

import android.content.Context
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.navigation.NavController
import com.mochyy.mochymusic.LocalPlayerConnection
import com.mochyy.mochymusic.R
import com.mochyy.mochymusic.constants.OfflineModeKey
import com.mochyy.mochymusic.profiles.ProfileActions
import com.mochyy.mochymusic.profiles.Profiles
import com.mochyy.mochymusic.ui.component.LocalMenuState
import com.mochyy.mochymusic.ui.component.SettingsGroup
import com.mochyy.mochymusic.ui.component.SettingsGroupStyle
import com.mochyy.mochymusic.ui.component.SettingsItem
import com.mochyy.mochymusic.ui.component.SubSettingsScaffold
import com.mochyy.mochymusic.ui.component.TopToaster
import com.mochyy.mochymusic.ui.screens.library.showConfirm
import com.mochyy.mochymusic.utils.rememberPreference
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

internal const val DeveloperModeRoute = "developer_mode"
internal val DeveloperModeKey = booleanPreferencesKey("hikariDeveloperMode")
enum class OnboardingPreview { NewUser, ReturningUser, LibraryUpgrade }

@Composable
internal fun DeveloperModeScreen(
    navController: NavController,
    onPreview: (OnboardingPreview) -> Unit,
) {
    val unlocked by rememberPreference(DeveloperModeKey, false)
    val testDrive = Profiles.active()?.testDriveFrom != null
    if (!unlocked && !testDrive) return
    val context = LocalContext.current
    val player = LocalPlayerConnection.current?.service
    val scope = rememberCoroutineScope()
    val menu = LocalMenuState.current
    val (offline, setOffline) = rememberPreference(OfflineModeKey, false)
    val startTitle = stringResource(R.string.dev_start_test_drive)
    val startMessage = stringResource(R.string.dev_test_drive_detail)
    SubSettingsScaffold(
        title = stringResource(R.string.dev_mode),
        onBack = { navController.navigateUp() },
    ) {
        val items = if (testDrive) {
            listOf(SettingsItem(
                title = { Text(stringResource(R.string.dev_end_test_drive)) },
                icon = painterResource(R.drawable.settings),
                onClick = { scope.launch { changeTestDrive(context) { ProfileActions.endTestDrive(context, player) } } },
            ))
        } else {
            listOf(
                previewItem(R.string.dev_replay_onboarding) { onPreview(OnboardingPreview.NewUser) },
                previewItem(R.string.dev_preview_returning) { onPreview(OnboardingPreview.ReturningUser) },
                previewItem(R.string.dev_preview_upgrade) { onPreview(OnboardingPreview.LibraryUpgrade) },
                SettingsItem(
                    title = { Text(startTitle) },
                    descriptionText = startMessage,
                    icon = painterResource(R.drawable.settings),
                    onClick = {
                        menu.showConfirm(title = startTitle, message = startMessage, action = startTitle) {
                            scope.launch { changeTestDrive(context) { ProfileActions.startTestDrive(context, player) } }
                        }
                    },
                ),
            )
        }
        val offlineSwitch = switchItem(
            key = "Offline mode",
            title = stringResource(R.string.settings_offline_mode),
            icon = painterResource(R.drawable.download),
            checked = offline,
            onCheckedChange = setOffline,
            description = stringResource(R.string.dev_offline_detail),
        )
        SettingsGroup(style = SettingsGroupStyle.Grouped, items = items + offlineSwitch)
    }
}

@Composable
private fun previewItem(title: Int, action: () -> Unit) = SettingsItem(
    title = { Text(stringResource(title)) },
    icon = painterResource(R.drawable.play),
    onClick = action,
)

internal suspend fun changeTestDrive(context: Context, action: suspend () -> Unit) {
    try {
        action()
    } catch (error: CancellationException) {
        throw error
    } catch (error: Exception) {
        timber.log.Timber.e(error, "Could not switch test drive")
        TopToaster.error(context.getString(R.string.dev_test_drive_failed))
    }
}
