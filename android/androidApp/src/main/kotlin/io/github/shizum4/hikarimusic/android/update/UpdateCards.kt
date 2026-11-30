/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.android.update

import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.close
import io.github.shizum4.hikarimusic.shared.generated.resources.update_later
import io.github.shizum4.hikarimusic.shared.generated.resources.update_now
import io.github.shizum4.hikarimusic.shared.generated.resources.update_splash_title
import io.github.shizum4.hikarimusic.shared.generated.resources.whats_new_title
import io.github.shizum4.hikarimusic.shared.ui.icons.HikariIcons
import org.jetbrains.compose.resources.stringResource

/**
 * Shown once when a new version appears while the app is open: what it brings, and a way to
 * the update page. Dismissing it leaves the Home banner as the reminder.
 */
@Composable
internal fun UpdateSplash(
    release: GitHubRelease,
    onUpdate: () -> Unit,
    onLater: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onLater,
        properties = DialogProperties(dismissOnBackPress = false, dismissOnClickOutside = false),
        icon = { Icon(HikariIcons.Outlined.NewReleases, contentDescription = null) },
        title = { Text(stringResource(Res.string.update_splash_title, release.version)) },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                when (release.feed.highlights.none { it.title.isNotBlank() }) {
                    true -> Text(release.body)
                    false -> release.feed.highlights.filter { it.title.isNotBlank() }.forEach { Highlight(it) }
                }
            }
        },
        confirmButton = { TextButton(onClick = onUpdate) { Text(stringResource(Res.string.update_now)) } },
        dismissButton = { TextButton(onClick = onLater) { Text(stringResource(Res.string.update_later)) } },
    )
}

/**
 * Home's What's new card after an update, like regular Hikari's 1.5 card: the version, its
 * highlights, and a close button. It stays until closed.
 */
@Composable
internal fun WhatsNewCard(
    release: GitHubRelease,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(24.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
    ) {
        Box {
            Column(
                modifier = Modifier.padding(20.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                    Surface(shape = RoundedCornerShape(14.dp), color = MaterialTheme.colorScheme.primary) {
                        Text(
                            release.version,
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                            color = MaterialTheme.colorScheme.onPrimary,
                            fontWeight = FontWeight.Bold,
                        )
                    }
                    Text(
                        stringResource(Res.string.whats_new_title),
                        style = MaterialTheme.typography.titleLarge,
                        fontWeight = FontWeight.Bold,
                    )
                }
                when (release.feed.highlights.none { it.title.isNotBlank() }) {
                    true -> Text(release.body, maxLines = 6, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    false -> release.feed.highlights.filter { it.title.isNotBlank() }.forEach { Highlight(it) }
                }
            }
            IconButton(onClick = onClose, modifier = Modifier.align(Alignment.TopEnd).padding(4.dp)) {
                Icon(HikariIcons.Outlined.Close, contentDescription = stringResource(Res.string.close))
            }
        }
    }
}

@Composable
private fun Highlight(highlight: UpdateHighlight) {
    Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(icon(highlight.icon), contentDescription = null, modifier = Modifier.size(24.dp), tint = MaterialTheme.colorScheme.primary)
        Column {
            Text(highlight.title, fontWeight = FontWeight.SemiBold)
            if (highlight.text.isNotBlank()) {
                Text(highlight.text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

/** latest.json names icons loosely; anything unknown gets the sparkle. */
private fun icon(name: String): ImageVector =
    when (name) {
        "sync" -> HikariIcons.Outlined.Sync
        "devices", "connect", "cast" -> HikariIcons.Outlined.Devices
        "download" -> HikariIcons.Outlined.Download
        "library" -> HikariIcons.Outlined.LibraryMusic
        "search" -> HikariIcons.Outlined.Search
        "design", "palette" -> HikariIcons.Outlined.Palette
        "update" -> HikariIcons.Outlined.Update
        "music" -> HikariIcons.Outlined.MusicNote
        "together", "group" -> HikariIcons.Outlined.Group
        else -> HikariIcons.Outlined.AutoAwesome
    }
