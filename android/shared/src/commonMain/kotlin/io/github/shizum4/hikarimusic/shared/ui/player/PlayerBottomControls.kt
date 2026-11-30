@file:OptIn(ExperimentalMaterial3ExpressiveApi::class)

package io.github.shizum4.hikarimusic.shared.ui.player

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.rememberSliderState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.shizum4.hikarimusic.shared.constants.QueuePeekHeight
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.hours
import io.github.shizum4.hikarimusic.shared.generated.resources.hours_and_minutes
import io.github.shizum4.hikarimusic.shared.generated.resources.less_than_one_minute
import io.github.shizum4.hikarimusic.shared.generated.resources.lyrics
import io.github.shizum4.hikarimusic.shared.generated.resources.queue
import io.github.shizum4.hikarimusic.shared.generated.resources.repeat
import io.github.shizum4.hikarimusic.shared.generated.resources.shuffle
import io.github.shizum4.hikarimusic.shared.generated.resources.minutes
import io.github.shizum4.hikarimusic.shared.generated.resources.more_options
import io.github.shizum4.hikarimusic.shared.generated.resources.mute
import io.github.shizum4.hikarimusic.shared.generated.resources.related
import io.github.shizum4.hikarimusic.shared.generated.resources.sleep_timer
import io.github.shizum4.hikarimusic.shared.generated.resources.sleep_timer_end_current_song_description
import io.github.shizum4.hikarimusic.shared.generated.resources.sleep_timer_remaining
import io.github.shizum4.hikarimusic.shared.generated.resources.unmute
import io.github.shizum4.hikarimusic.shared.generated.resources.up_next
import io.github.shizum4.hikarimusic.shared.generated.resources.volume
import io.github.shizum4.hikarimusic.shared.model.RepeatMode
import io.github.shizum4.hikarimusic.shared.model.isVideoSong
import io.github.shizum4.hikarimusic.shared.model.isVideoType
import io.github.shizum4.hikarimusic.shared.playback.LocalPlayerSession
import io.github.shizum4.hikarimusic.shared.playback.SleepTimerState
import io.github.shizum4.hikarimusic.shared.ui.LocalIsTv
import io.github.shizum4.hikarimusic.shared.ui.components.PlayerConnectedButtonGroup
import io.github.shizum4.hikarimusic.shared.ui.components.focusOutline
import io.github.shizum4.hikarimusic.shared.ui.components.formatSleepTimerRemaining
import io.github.shizum4.hikarimusic.shared.ui.components.playerControlBlend
import io.github.shizum4.hikarimusic.shared.ui.components.playerInactiveControlContainerColor
import io.github.shizum4.hikarimusic.shared.ui.haptics.HapticEvent
import io.github.shizum4.hikarimusic.shared.ui.haptics.rememberHikariHaptics
import io.github.shizum4.hikarimusic.shared.ui.icons.HikariIcons
import io.github.shizum4.hikarimusic.shared.ui.navigation.navigationPopupSource
import io.github.shizum4.hikarimusic.shared.ui.playback.retainPlaybackKeyFocus
import io.github.shizum4.hikarimusic.shared.utils.Logger
import io.github.shizum4.hikarimusic.shared.youtube.playback.PlaybackResource
import org.jetbrains.compose.resources.pluralStringResource
import org.jetbrains.compose.resources.stringResource

@Composable
internal fun Modifier.focusedPlayerBorder(
    shape: Shape,
    color: Color = MaterialTheme.colorScheme.primary,
    borderWidth: Dp = 3.dp,
): Modifier = focusOutline(shape, color, borderWidth)

@Composable
internal fun PlayerBottomControls(
    sleepTimerState: SleepTimerState,
    onShowSleepTimer: () -> Unit,
    isShuffleOn: Boolean,
    onToggleShuffle: (() -> Unit)?,
    repeatMode: Int,
    onToggleRepeat: () -> Unit,
    navigationBarBottomPadding: Dp,
    onOpenQueue: () -> Unit,
    isLyricsVisible: Boolean,
    onIsLyricsVisibleChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    isListenTogetherGuest: Boolean = false,
    onShowPlayerMenu: (() -> Unit)? = null,
) {
    // ArchiveTune layout: a volume slider, then round queue/lyrics/sleep/shuffle/repeat buttons and the Connect pill.
    val hapticManager = rememberHikariHaptics()
    Column(
        modifier =
            modifier
                .fillMaxWidth()
                .focusProperties { canFocus = false }
                .padding(horizontal = 20.dp)
                .padding(bottom = navigationBarBottomPadding + 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Spacer(modifier = Modifier.height(8.dp))
        Row(Modifier.height(NowPlayingTabsHeight - 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) { PlayerVolumeControl() }
            LocalPlayerSession.current?.currentSong?.collectAsState()?.value?.let {
                LocalPlayerPlatform.current.DownloadButton(it)
            }
        }
        Spacer(modifier = Modifier.height(8.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                PlayerRoundButton(HikariIcons.AutoMirrored.Rounded.QueueMusic, stringResource(Res.string.queue), onClick = {
                    hapticManager.perform(HapticEvent.PRESS)
                    onOpenQueue()
                })
                PlayerRoundButton(HikariIcons.Default.Lyrics, stringResource(Res.string.lyrics), checked = isLyricsVisible, onClick = {
                    hapticManager.toggle(!isLyricsVisible)
                    onIsLyricsVisibleChange(!isLyricsVisible)
                })
                if (!isListenTogetherGuest) {
                    PlayerRoundButton(
                        HikariIcons.Default.Bedtime,
                        sleepTimerContentDescription(sleepTimerState),
                        checked = sleepTimerState.isActive,
                        onClick = {
                            hapticManager.perform(HapticEvent.PRESS)
                            onShowSleepTimer()
                        },
                    )
                    onToggleShuffle?.let { toggleShuffle ->
                        PlayerRoundButton(HikariIcons.Rounded.Shuffle, stringResource(Res.string.shuffle), checked = isShuffleOn, onClick = {
                            hapticManager.toggle(!isShuffleOn)
                            toggleShuffle()
                        })
                    }
                    PlayerRoundButton(
                        if (repeatMode == 1) HikariIcons.Rounded.RepeatOne else HikariIcons.Rounded.Repeat,
                        stringResource(Res.string.repeat),
                        checked = repeatMode != 0,
                        onClick = {
                            hapticManager.perform(HapticEvent.PRESS)
                            onToggleRepeat()
                        },
                    )
                }
                // The phone player has the menu beside the title, the tablet layout keeps it here.
                onShowPlayerMenu?.let { PlayerRoundButton(HikariIcons.Default.MoreVert, stringResource(Res.string.more_options), it) }
            }
            LocalPlayerPlatform.current.ConnectButton()
        }
    }
}

/** the room the volume row takes above the player's buttons */
internal val NowPlayingTabsHeight = 56.dp

/** A round translucent player button, as ArchiveTune draws its secondary controls. */
@Composable
internal fun PlayerRoundButton(
    icon: ImageVector,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    checked: Boolean = false,
    size: Dp = 44.dp,
) {
    val colors = MaterialTheme.colorScheme
    Surface(
        onClick = onClick,
        shape = CircleShape,
        color = if (checked) colors.primary.copy(alpha = 0.35f) else colors.onSurface.copy(alpha = 0.10f),
        contentColor = colors.onSurface,
        modifier = modifier.size(size).focusedPlayerBorder(CircleShape).semantics { contentDescription = description },
    ) {
        Box(contentAlignment = Alignment.Center) { Icon(icon, contentDescription = null, modifier = Modifier.size(size * 0.5f)) }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun PlayerVolumeControl() {
    val playerConnection = LocalPlayerSession.current ?: return
    val volume by playerConnection.volume.collectWhilePlayerActive()
    val sliderState = rememberSliderState(value = volume)
    sliderState.value = volume
    val volumeDescription = stringResource(Res.string.volume)
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(HikariIcons.AutoMirrored.Filled.VolumeUp, contentDescription = null, tint = MaterialTheme.colorScheme.onSurface)
        Slider(
            state = sliderState,
            onValueChange = playerConnection::setVolume,
            modifier = Modifier.retainPlaybackKeyFocus().weight(1f).semantics { contentDescription = volumeDescription },
        )
    }
}

internal fun shouldShowVideoButton(
    isListenTogetherGuest: Boolean,
    hideVideoSongs: Boolean,
    videoPlaybackEnabled: Boolean,
    songId: String?,
    musicVideoType: String?,
    isLocalSong: Boolean,
    isUploadedSong: Boolean,
): Boolean {
    if (isListenTogetherGuest) return false
    if (hideVideoSongs || !videoPlaybackEnabled) return false
    if (songId == null) return false
    if (isLocalSong || isUploadedSong || songId.startsWith("local_")) return false
    return true
}

@Composable
internal fun sleepTimerContentDescription(state: SleepTimerState): String {
    if (state.isActive && state.stopAfterCurrentSong) return stringResource(Res.string.sleep_timer_end_current_song_description)
    val remainingMs = state.remainingMs?.takeIf { state.isActive } ?: return stringResource(Res.string.sleep_timer)
    val totalMinutes = (remainingMs / 60_000L).coerceAtLeast(0L)
    val hours = totalMinutes / 60L
    val minutes = totalMinutes % 60L
    val duration =
        when {
            hours > 0L && minutes > 0L -> {
                stringResource(
                    Res.string.hours_and_minutes,
                    pluralStringResource(Res.plurals.hours, hours.toInt(), hours),
                    pluralStringResource(Res.plurals.minutes, minutes.toInt(), minutes),
                )
            }

            hours > 0L -> {
                pluralStringResource(Res.plurals.hours, hours.toInt(), hours)
            }

            totalMinutes > 0L -> {
                pluralStringResource(Res.plurals.minutes, totalMinutes.toInt(), totalMinutes)
            }

            else -> {
                stringResource(Res.string.less_than_one_minute)
            }
        }
    return stringResource(Res.string.sleep_timer_remaining, duration)
}
