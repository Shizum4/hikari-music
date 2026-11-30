package io.github.shizum4.hikarimusic.android.ui.components

import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import io.github.shizum4.hikarimusic.android.profiles.ProfilePhotos
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.cancel
import io.github.shizum4.hikarimusic.shared.generated.resources.listen_together
import io.github.shizum4.hikarimusic.shared.generated.resources.profile_add
import io.github.shizum4.hikarimusic.shared.generated.resources.profile_choose_photo
import io.github.shizum4.hikarimusic.shared.generated.resources.profile_edit
import io.github.shizum4.hikarimusic.shared.generated.resources.profile_name
import io.github.shizum4.hikarimusic.shared.generated.resources.profile_photo_failed
import io.github.shizum4.hikarimusic.shared.generated.resources.profile_remove_photo
import io.github.shizum4.hikarimusic.shared.generated.resources.save
import io.github.shizum4.hikarimusic.shared.profiles.Profile
import io.github.shizum4.hikarimusic.shared.profiles.Profiles
import io.github.shizum4.hikarimusic.shared.settings.Settings
import io.github.shizum4.hikarimusic.shared.ui.components.AccountPopupDialog
import io.github.shizum4.hikarimusic.shared.ui.components.ProfileAvatar
import io.github.shizum4.hikarimusic.shared.ui.components.ProfileMenuRow
import io.github.shizum4.hikarimusic.shared.ui.components.ProfileMenuSection
import io.github.shizum4.hikarimusic.shared.ui.icons.MetrolistIcons
import io.github.shizum4.hikarimusic.shared.ui.tv.RequestTvFocus
import io.github.shizum4.hikarimusic.shared.ui.tv.tvFocusHighlight
import kotlinx.coroutines.launch
import org.jetbrains.compose.resources.getString
import org.jetbrains.compose.resources.stringResource

/** The top bar's profile menu: the profiles on this device first (like Hikari), then History, Statistics, Integrations, Settings. */
@Composable
fun AccountMenu(
    onClose: () -> Unit,
    onNavigateToHistory: (() -> Unit)? = null,
    onNavigateToStatistics: () -> Unit,
    onNavigateToIntegrations: () -> Unit,
    onNavigateToSettings: () -> Unit,
    onNavigateToListenTogether: (() -> Unit)? = null,
    // (profile, isNew); the caller shows ProfileEditDialog, which outlives this menu
    onEditProfile: (Profile, Boolean) -> Unit,
) {
    val initialFocusRequester = remember { FocusRequester() }
    RequestTvFocus(initialFocusRequester)

    AccountPopupDialog(
        onDismiss = onClose,
        onNavigateToHistory = onNavigateToHistory,
        onNavigateToStatistics = onNavigateToStatistics,
        onNavigateToIntegrations = onNavigateToIntegrations,
        onNavigateToSettings = onNavigateToSettings,
        initialFocusRequester = initialFocusRequester,
        focusModifier = { shape -> Modifier.tvFocusHighlight(shape) },
        beforeMenuContent = { dismiss ->
            val profiles = Profiles.decode(Settings.shared.hikariProfilesJson).orEmpty()
            ProfileMenuSection(
                profiles = profiles,
                currentId = Settings.shared.currentProfileId,
                onSwitch = { profile -> dismiss { Profiles.switchTo(profile.id) } },
                onEdit = { profile -> dismiss { onEditProfile(profile, false) } },
                onAdd = { dismiss { onEditProfile(Profile(Profiles.newId(), ""), true) } },
            )
            if (onNavigateToListenTogether != null && Settings.shared.listenTogetherEnabled) {
                ProfileMenuRow(
                    title = stringResource(Res.string.listen_together),
                    icon = MetrolistIcons.Outlined.Group,
                    onClick = { dismiss(onNavigateToListenTogether) },
                )
            }
        },
    )
}

@Composable
fun ProfileEditDialog(
    profile: Profile,
    isNew: Boolean,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var name by remember { mutableStateOf(profile.name) }
    var photo by remember { mutableStateOf(profile.photo) }
    // photos written in this dialog; the ones not kept are deleted when it closes
    val written = remember { mutableListOf<String>() }
    val picker =
        rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
            if (uri == null) return@rememberLauncherForActivityResult
            scope.launch {
                val saved = ProfilePhotos.save(context, uri, profile.id)
                if (saved == null) {
                    Toast.makeText(context, getString(Res.string.profile_photo_failed), Toast.LENGTH_SHORT).show()
                } else {
                    written += saved
                    photo = saved
                }
            }
        }

    fun close(kept: String) {
        written.filter { it != kept }.forEach { ProfilePhotos.delete(context, it) }
        onDismiss()
    }
    AlertDialog(
        onDismissRequest = { close(profile.photo) },
        title = { Text(stringResource(if (isNew) Res.string.profile_add else Res.string.profile_edit)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                ProfileAvatar(profile.copy(name = name, photo = photo), 72.dp)
                TextButton(onClick = {
                    picker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                }) { Text(stringResource(Res.string.profile_choose_photo)) }
                if (photo.isNotEmpty()) {
                    TextButton(onClick = { photo = "" }) { Text(stringResource(Res.string.profile_remove_photo)) }
                }
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it.take(40) },
                    label = { Text(stringResource(Res.string.profile_name)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
                )
            }
        },
        confirmButton = {
            TextButton(enabled = name.isNotBlank(), onClick = {
                val saved = profile.copy(name = name.trim(), photo = photo)
                val stored = if (isNew) Profiles.add(saved) else Profiles.update(saved).let { true }
                if (stored) {
                    if (!isNew && profile.photo != photo) ProfilePhotos.delete(context, profile.photo)
                    close(photo)
                } else {
                    close(profile.photo)
                }
            }) { Text(stringResource(Res.string.save)) }
        },
        dismissButton = { TextButton(onClick = { close(profile.photo) }) { Text(stringResource(Res.string.cancel)) } },
    )
}
