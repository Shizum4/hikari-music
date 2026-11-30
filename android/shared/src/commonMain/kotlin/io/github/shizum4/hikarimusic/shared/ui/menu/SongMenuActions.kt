package io.github.shizum4.hikarimusic.shared.ui.menu

import androidx.compose.runtime.Composable
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.add_to_playlist
import io.github.shizum4.hikarimusic.shared.generated.resources.adjust_audio_equalizer
import io.github.shizum4.hikarimusic.shared.generated.resources.allow_song_to_be_liked_again
import io.github.shizum4.hikarimusic.shared.generated.resources.block_artist
import io.github.shizum4.hikarimusic.shared.generated.resources.dislike_song
import io.github.shizum4.hikarimusic.shared.generated.resources.dislike_this_song_on_youtube_music
import io.github.shizum4.hikarimusic.shared.generated.resources.equalizer
import io.github.shizum4.hikarimusic.shared.generated.resources.playback_speed
import io.github.shizum4.hikarimusic.shared.generated.resources.remove_dislike
import io.github.shizum4.hikarimusic.shared.generated.resources.share
import io.github.shizum4.hikarimusic.shared.generated.resources.start_radio
import io.github.shizum4.hikarimusic.shared.generated.resources.suggest_to_host
import io.github.shizum4.hikarimusic.shared.generated.resources.tempo_and_pitch
import io.github.shizum4.hikarimusic.shared.generated.resources.view_album
import io.github.shizum4.hikarimusic.shared.generated.resources.view_podcast
import io.github.shizum4.hikarimusic.shared.ui.LocalIsTv
import io.github.shizum4.hikarimusic.shared.ui.components.PlayerMenuAction
import io.github.shizum4.hikarimusic.shared.ui.icons.HikariIcons
import org.jetbrains.compose.resources.stringResource

@Composable
fun songPrimaryActions(
    onDismiss: () -> Unit,
    isGuest: Boolean = false,
    onStartRadio: (() -> Unit)? = null,
    onAddToPlaylist: (() -> Unit)? = null,
    onShare: (() -> Unit)? = null,
    onAltShare: (() -> Unit)? = null,
    playbackEnabled: Boolean = true,
): List<PlayerMenuAction> =
    listOfNotNull(
        onStartRadio?.takeUnless { isGuest }?.let {
            action(HikariIcons.Outlined.Sensors, stringResource(Res.string.start_radio), onDismiss, it).copy(enabled = playbackEnabled)
        },
        onAddToPlaylist?.let {
            PlayerMenuAction(HikariIcons.AutoMirrored.Outlined.PlaylistAdd, stringResource(Res.string.add_to_playlist), onClick = it)
        },
        onShare?.takeUnless { LocalIsTv.current }?.let {
            action(HikariIcons.Outlined.Share, stringResource(Res.string.share), onDismiss, it, onLongClick = onAltShare)
        },
    )

@Composable
fun dislikeMenuAction(
    isDisliked: Boolean,
    onDismiss: () -> Unit,
    onDislike: (() -> Unit)?,
    showDescription: Boolean = false,
): PlayerMenuAction? =
    onDislike?.let {
        action(
            if (isDisliked) HikariIcons.Filled.ThumbDown else HikariIcons.Outlined.ThumbDown,
            stringResource(if (isDisliked) Res.string.remove_dislike else Res.string.dislike_song),
            onDismiss,
            it,
            description =
                if (showDescription) {
                    stringResource(
                        if (isDisliked) Res.string.allow_song_to_be_liked_again else Res.string.dislike_this_song_on_youtube_music,
                    )
                } else {
                    null
                },
        )
    }

@Composable
fun blockArtistMenuAction(
    onDismiss: () -> Unit,
    onBlockArtist: (() -> Unit)?,
    description: String? = null,
): PlayerMenuAction? =
    onBlockArtist?.let {
        action(HikariIcons.Outlined.Block, stringResource(Res.string.block_artist), onDismiss, it, description)
    }

@Composable
fun albumNavigationMenuAction(
    onDismiss: () -> Unit,
    onGoToAlbum: (() -> Unit)?,
    description: String? = null,
    isPodcast: Boolean = false,
): PlayerMenuAction? =
    onGoToAlbum?.let {
        action(
            HikariIcons.Outlined.Album,
            stringResource(if (isPodcast) Res.string.view_podcast else Res.string.view_album),
            onDismiss,
            it,
            description,
        )
    }

@Composable
fun suggestToHostMenuAction(
    onDismiss: () -> Unit,
    onSuggest: () -> Unit,
): PlayerMenuAction =
    action(HikariIcons.AutoMirrored.Outlined.QueueMusic, stringResource(Res.string.suggest_to_host), onDismiss, onSuggest)

@Composable
fun equalizerMenuAction(
    onOpen: () -> Unit,
    showDescription: Boolean = true,
): PlayerMenuAction =
    PlayerMenuAction(
        HikariIcons.Outlined.BarChart,
        stringResource(Res.string.equalizer),
        if (showDescription) stringResource(Res.string.adjust_audio_equalizer) else null,
        onClick = onOpen,
    )

@Composable
fun tempoPitchMenuAction(
    varispeed: Boolean,
    onOpen: () -> Unit,
): PlayerMenuAction =
    PlayerMenuAction(
        HikariIcons.Outlined.Tune,
        stringResource(if (varispeed) Res.string.playback_speed else Res.string.tempo_and_pitch),
        onClick = onOpen,
    )
