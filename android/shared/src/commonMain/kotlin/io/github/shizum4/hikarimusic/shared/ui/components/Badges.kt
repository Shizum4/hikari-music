package io.github.shizum4.hikarimusic.shared.ui.components

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.downloaded
import io.github.shizum4.hikarimusic.shared.generated.resources.explicit
import io.github.shizum4.hikarimusic.shared.generated.resources.liked
import io.github.shizum4.hikarimusic.shared.generated.resources.live
import io.github.shizum4.hikarimusic.shared.generated.resources.new_badge
import io.github.shizum4.hikarimusic.shared.generated.resources.pinned
import io.github.shizum4.hikarimusic.shared.generated.resources.saved_to_library
import io.github.shizum4.hikarimusic.shared.model.AlbumItem
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.model.YTItem
import io.github.shizum4.hikarimusic.shared.model.isLive
import io.github.shizum4.hikarimusic.shared.state.SongLikeState
import io.github.shizum4.hikarimusic.shared.state.SongMetadataState
import io.github.shizum4.hikarimusic.shared.ui.icons.HikariIcons
import io.github.shizum4.hikarimusic.shared.ui.icons.SongStatusIcons
import org.jetbrains.compose.resources.stringResource

val LocalDownloadedSongIds = compositionLocalOf<Set<String>> { emptySet() }
val LocalSongDownloadProgress = compositionLocalOf<Map<String, Float>> { emptyMap() }

@Composable
fun collectionDownloadProgress(songs: List<SongItem>): Float? {
    val pending = LocalSongDownloadProgress.current
    val downloaded = LocalDownloadedSongIds.current
    val ids = songs.asSequence().filterNot { it.isLocal || it.isUnavailable }.map { it.id }.toSet()
    if (ids.isEmpty() || ids.none(pending::containsKey) && !downloaded.containsAll(ids)) return null
    return ids.sumOf { if (it in downloaded) 1.0 else (pending[it] ?: 0f).toDouble() }.toFloat() / ids.size
}

@Composable
fun ExplicitBadge(modifier: Modifier = Modifier) {
    Icon(
        imageVector = SongStatusIcons.Explicit,
        contentDescription = stringResource(Res.string.explicit),
        tint = Color.Unspecified,
        modifier = modifier.offset(y = 1.dp).size(13.dp),
    )
}

@Composable
fun ItemStatusBadges(
    item: YTItem,
    isDownloaded: Boolean = false,
    showExplicit: Boolean = true,
) {
    val songId = (item as? SongItem)?.id
    val downloaded = isDownloaded || (songId != null && songId in LocalDownloadedSongIds.current)
    when (item) {
        is SongItem -> {
            SongStatusBadges(item, downloaded, showExplicit)
        }

        is AlbumItem -> {
            if (item.isNew || item.isExplicit) {
                Row(
                    modifier = Modifier.padding(end = 3.dp),
                    horizontalArrangement = Arrangement.spacedBy(2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (item.isNew) NewBadge()
                    if (item.isExplicit) ExplicitBadge()
                }
            }
        }

        else -> {}
    }
}

@Composable
fun LiveBadge(
    modifier: Modifier = Modifier,
    compact: Boolean = false,
    color: Color = MaterialTheme.colorScheme.error,
) {
    val shown by LocalVisualWorkActive.current.collectAsState()
    // The pulse clock exists only while the window shows content; a hidden badge draws a still dot.
    val dotAlpha =
        if (shown) {
            rememberInfiniteTransition(label = "LiveBadgePulse").animateFloat(
                initialValue = 1f,
                targetValue = 0.35f,
                animationSpec =
                    infiniteRepeatable(
                        animation = tween(durationMillis = 800, easing = LinearEasing),
                        repeatMode = RepeatMode.Reverse,
                    ),
                label = "LiveDotAlpha",
            )
        } else {
            null
        }

    val dotSize = if (compact) 4.5.dp else 6.dp
    val spacing = if (compact) 3.dp else 4.dp
    val fontSize = if (compact) 9.sp else 11.sp

    Row(
        modifier = modifier,
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(spacing),
    ) {
        Box(
            modifier =
                Modifier
                    .size(dotSize)
                    // Reading the alpha while drawing repaints only the dot, without recomposing the badge.
                    .drawBehind { drawCircle(color.copy(alpha = dotAlpha?.value ?: 1f)) },
        )
        Text(
            text = stringResource(Res.string.live),
            style =
                MaterialTheme.typography.labelSmall.copy(
                    fontSize = fontSize,
                    fontWeight = FontWeight.Bold,
                    color = color,
                    letterSpacing = if (compact) 0.3.sp else 0.5.sp,
                ),
        )
    }
}

@Composable
fun NewBadge(modifier: Modifier = Modifier) {
    Surface(
        color = MaterialTheme.colorScheme.secondaryContainer,
        shape =
            androidx.compose.foundation.shape
                .RoundedCornerShape(2.dp),
        modifier = modifier.height(14.dp),
    ) {
        Box(
            modifier = Modifier.padding(horizontal = 4.dp),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                stringResource(Res.string.new_badge),
                style =
                    MaterialTheme.typography.labelSmall.copy(
                        fontSize = 8.sp,
                        fontWeight = FontWeight.Bold,
                        color = MaterialTheme.colorScheme.onSecondaryContainer,
                    ),
            )
        }
    }
}

@Composable
fun SongStatusBadges(
    song: SongItem,
    isDownloaded: Boolean = false,
    showExplicit: Boolean = true,
) {
    val isLiked = SongLikeState.isLiked(song.id)
    val isInLibrary = SongMetadataState.isInLibrary(song)
    val downloadProgress = LocalSongDownloadProgress.current[song.id]
    if (!isLiked && !isInLibrary && !isDownloaded && downloadProgress == null && !(showExplicit && song.isExplicit) && !song.isNew &&
        !song.isLive
    ) {
        return
    }

    Row(
        modifier = Modifier.padding(end = 3.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (song.isLive) LiveBadge(compact = true)
        if (song.isNew) NewBadge()
        if (isLiked) {
            Icon(
                imageVector = SongStatusIcons.Liked,
                contentDescription = stringResource(Res.string.liked),
                tint = Color.Unspecified,
                modifier = Modifier.offset(y = 1.dp).size(13.dp),
            )
        }
        if (isInLibrary) {
            Icon(
                imageVector = SongStatusIcons.Saved,
                contentDescription = stringResource(Res.string.saved_to_library),
                tint = Color.Unspecified,
                modifier = Modifier.offset(y = 1.dp).size(10.dp),
            )
        }
        if (isDownloaded) {
            Icon(
                imageVector = SongStatusIcons.Downloaded,
                contentDescription = stringResource(Res.string.downloaded),
                tint = Color.Unspecified,
                modifier = Modifier.offset(y = 1.dp).size(13.dp),
            )
        } else if (downloadProgress != null) {
            CircularProgressIndicator(progress = { downloadProgress }, modifier = Modifier.size(13.dp), strokeWidth = 1.5.dp)
        }
        if (showExplicit && song.isExplicit) {
            ExplicitBadge()
        }
    }
}

@Composable
fun SpeedDialPinBadge(modifier: Modifier = Modifier) {
    Surface(
        modifier = modifier.size(24.dp),
        shape = CircleShape,
        color = MaterialTheme.colorScheme.surface.copy(alpha = 0.9f),
        contentColor = MaterialTheme.colorScheme.primary,
        shadowElevation = 2.dp,
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(
                HikariIcons.Filled.PushPin,
                contentDescription = stringResource(Res.string.pinned),
                modifier = Modifier.size(14.dp),
            )
        }
    }
}
