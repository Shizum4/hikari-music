/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.shared.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.edit
import io.github.shizum4.hikarimusic.shared.generated.resources.profile_add
import io.github.shizum4.hikarimusic.shared.generated.resources.profile_in_use
import io.github.shizum4.hikarimusic.shared.profiles.Profile
import io.github.shizum4.hikarimusic.shared.ui.components.images.AsyncImage
import io.github.shizum4.hikarimusic.shared.ui.icons.MetrolistIcons
import io.github.shizum4.hikarimusic.shared.ui.settings.SettingsNavigationRow
import org.jetbrains.compose.resources.stringResource

/** Hikari's ViewerAvatar: the photo in a circle, or the name's first letter on the accent tint */
@Composable
fun ProfileAvatar(
    profile: Profile?,
    size: Dp,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier.size(size).clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer),
        contentAlignment = Alignment.Center,
    ) {
        val photo = profile?.photo.orEmpty()
        if (photo.isNotEmpty()) {
            AsyncImage(url = "file://$photo", modifier = Modifier.fillMaxSize())
        } else {
            Text(
                profile
                    ?.name
                    .orEmpty()
                    .trim()
                    .take(1)
                    .uppercase(),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.onSecondaryContainer,
            )
        }
    }
}

/** Everyone on this device: a tap switches, the pencil edits name and photo, the last row adds someone. */
@Composable
fun ProfileMenuSection(
    profiles: List<Profile>,
    currentId: String,
    onSwitch: (Profile) -> Unit,
    onEdit: (Profile) -> Unit,
    onAdd: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        profiles.forEach { profile ->
            val current = profile.id == currentId
            SettingsNavigationRow(
                title = profile.name,
                subtitle = if (current) stringResource(Res.string.profile_in_use) else null,
                icon = MetrolistIcons.Filled.AccountCircle,
                iconSize = 32.dp,
                customIcon = { ProfileAvatar(profile, 40.dp) },
                first = profile == profiles.first(),
                last = false,
                onClick = { onSwitch(profile) },
                trailingContent = {
                    IconButton(onClick = { onEdit(profile) }) {
                        Icon(MetrolistIcons.Outlined.Edit, stringResource(Res.string.edit))
                    }
                },
            )
        }
        SettingsNavigationRow(
            title = stringResource(Res.string.profile_add),
            icon = MetrolistIcons.Filled.Add,
            iconSize = 28.dp,
            iconTint = MaterialTheme.colorScheme.primary,
            first = profiles.isEmpty(),
            last = true,
            onClick = onAdd,
            trailingContent = null,
        )
    }
}

/** a single row of the profile menu, drawn like its other rows */
@Composable
fun ProfileMenuRow(
    title: String,
    icon: ImageVector,
    onClick: () -> Unit,
) {
    SettingsNavigationRow(
        title = title,
        icon = icon,
        iconSize = 28.dp,
        iconTint = MaterialTheme.colorScheme.primary,
        first = true,
        last = true,
        onClick = onClick,
        trailingContent = null,
    )
}
