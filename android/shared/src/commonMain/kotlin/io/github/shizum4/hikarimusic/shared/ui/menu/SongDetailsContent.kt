/**
 * Metrolist Project (C) 2026
 * Licensed under GPL-3.0 | See git history for contributors
 */

package io.github.shizum4.hikarimusic.shared.ui.menu

import androidx.compose.foundation.background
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.shizum4.hikarimusic.shared.api.ReturnYouTubeDislike
import io.github.shizum4.hikarimusic.shared.api.SongPlayerInformation
import io.github.shizum4.hikarimusic.shared.api.SongWatchInformation
import io.github.shizum4.hikarimusic.shared.api.VideoVotes
import io.github.shizum4.hikarimusic.shared.db.MusicDatabase
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.about
import io.github.shizum4.hikarimusic.shared.generated.resources.album
import io.github.shizum4.hikarimusic.shared.generated.resources.artist
import io.github.shizum4.hikarimusic.shared.generated.resources.bitrate
import io.github.shizum4.hikarimusic.shared.generated.resources.bitrate_value
import io.github.shizum4.hikarimusic.shared.generated.resources.cached_audio
import io.github.shizum4.hikarimusic.shared.generated.resources.client
import io.github.shizum4.hikarimusic.shared.generated.resources.codecs
import io.github.shizum4.hikarimusic.shared.generated.resources.description
import io.github.shizum4.hikarimusic.shared.generated.resources.detail_add_token
import io.github.shizum4.hikarimusic.shared.generated.resources.detail_available
import io.github.shizum4.hikarimusic.shared.generated.resources.detail_in_library
import io.github.shizum4.hikarimusic.shared.generated.resources.detail_remove_token
import io.github.shizum4.hikarimusic.shared.generated.resources.details
import io.github.shizum4.hikarimusic.shared.generated.resources.dislikes
import io.github.shizum4.hikarimusic.shared.generated.resources.duration
import io.github.shizum4.hikarimusic.shared.generated.resources.explicit
import io.github.shizum4.hikarimusic.shared.generated.resources.file_size
import io.github.shizum4.hikarimusic.shared.generated.resources.itag
import io.github.shizum4.hikarimusic.shared.generated.resources.likes
import io.github.shizum4.hikarimusic.shared.generated.resources.listening_times
import io.github.shizum4.hikarimusic.shared.generated.resources.local_file
import io.github.shizum4.hikarimusic.shared.generated.resources.loudness
import io.github.shizum4.hikarimusic.shared.generated.resources.loudness_value
import io.github.shizum4.hikarimusic.shared.generated.resources.media_id
import io.github.shizum4.hikarimusic.shared.generated.resources.mime_type
import io.github.shizum4.hikarimusic.shared.generated.resources.no
import io.github.shizum4.hikarimusic.shared.generated.resources.no_song_selected
import io.github.shizum4.hikarimusic.shared.generated.resources.percent_symbol
import io.github.shizum4.hikarimusic.shared.generated.resources.profile
import io.github.shizum4.hikarimusic.shared.generated.resources.sample_rate
import io.github.shizum4.hikarimusic.shared.generated.resources.sample_rate_value
import io.github.shizum4.hikarimusic.shared.generated.resources.source
import io.github.shizum4.hikarimusic.shared.generated.resources.statistics
import io.github.shizum4.hikarimusic.shared.generated.resources.subscribers
import io.github.shizum4.hikarimusic.shared.generated.resources.title
import io.github.shizum4.hikarimusic.shared.generated.resources.total_listening
import io.github.shizum4.hikarimusic.shared.generated.resources.total_time_listening
import io.github.shizum4.hikarimusic.shared.generated.resources.upload_date
import io.github.shizum4.hikarimusic.shared.generated.resources.video_stats_resolution
import io.github.shizum4.hikarimusic.shared.generated.resources.video_stats_video_codec
import io.github.shizum4.hikarimusic.shared.generated.resources.views
import io.github.shizum4.hikarimusic.shared.generated.resources.volume
import io.github.shizum4.hikarimusic.shared.generated.resources.yes
import io.github.shizum4.hikarimusic.shared.generated.resources.youtube_music
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.settings.displayName
import io.github.shizum4.hikarimusic.shared.state.GlobalYouTubeRepository
import io.github.shizum4.hikarimusic.shared.ui.components.Scrollbar
import io.github.shizum4.hikarimusic.shared.ui.components.images.AsyncImage
import io.github.shizum4.hikarimusic.shared.ui.components.loadingShimmer
import io.github.shizum4.hikarimusic.shared.ui.components.playbackMarquee
import io.github.shizum4.hikarimusic.shared.ui.icons.MetrolistIcons
import io.github.shizum4.hikarimusic.shared.ui.screens.statisticsDuration
import io.github.shizum4.hikarimusic.shared.ui.statistics.StatisticsFormatter
import io.github.shizum4.hikarimusic.shared.ui.theme.currentAppLocaleList
import io.github.shizum4.hikarimusic.shared.ui.utils.rememberFileSizeFormatter
import io.github.shizum4.hikarimusic.shared.ui.utils.segmentedGroupShape
import io.github.shizum4.hikarimusic.shared.ui.utils.verticalScrollWithDrag
import io.github.shizum4.hikarimusic.shared.utils.formatDuration
import io.github.shizum4.hikarimusic.shared.utils.formatLoudness
import io.github.shizum4.hikarimusic.shared.utils.isDesktop
import io.github.shizum4.hikarimusic.shared.utils.parseAudienceCount
import io.github.shizum4.hikarimusic.shared.youtube.playback.PlaybackResource
import org.jetbrains.compose.resources.pluralStringResource
import org.jetbrains.compose.resources.stringResource
import kotlin.math.roundToInt

@Composable
fun SongDetailsContent(
    song: SongItem?,
    database: MusicDatabase,
    playbackResource: PlaybackResource? = null,
    volume: Float? = null,
    durationMs: Long? = null,
    modifier: Modifier = Modifier,
) {
    if (song == null) {
        Text(stringResource(Res.string.no_song_selected), modifier = modifier.padding(24.dp))
        return
    }
    key(song.id) {
        val formatFileSize = rememberFileSizeFormatter()
        val languageTag = currentAppLocaleList()[0].toLanguageTag()
        val numbers = remember(languageTag) { StatisticsFormatter(languageTag) }
        val runtimeResource = playbackResource?.takeIf { it.videoId == song.id }
        val localSong by remember(database, song.id) { database.dao().song(song.id) }.collectAsState(initial = null)
        val listeningStats by remember(database, song.id) { database.dao().songListeningTotals(song.id) }.collectAsState(initial = null)
        var playerInformation by remember { mutableStateOf<SongPlayerInformation?>(null) }
        var watchInformation by remember { mutableStateOf<SongWatchInformation?>(null) }
        var playerInformationLoading by remember { mutableStateOf(!song.isLocal) }
        var watchInformationLoading by remember { mutableStateOf(!song.isLocal) }
        var votes by remember { mutableStateOf<VideoVotes?>(null) }
        var votesLoading by remember { mutableStateOf(!song.isLocal) }
        LaunchedEffect(song.id) {
            if (!song.isLocal) {
                try {
                    playerInformation = GlobalYouTubeRepository.instance.getSongPlayerInformation(song.id)
                } finally {
                    playerInformationLoading = false
                }
            }
        }
        LaunchedEffect(song.id) {
            if (!song.isLocal) {
                try {
                    votes = ReturnYouTubeDislike.votes(song.id)
                } finally {
                    votesLoading = false
                }
            }
        }
        LaunchedEffect(song.id, languageTag) {
            if (!song.isLocal) {
                watchInformationLoading = true
                try {
                    watchInformation = GlobalYouTubeRepository.instance.getSongWatchInformation(song.id, languageTag)
                } finally {
                    watchInformationLoading = false
                }
            }
        }
        val storedSong = localSong?.song
        val storedFormat = localSong?.format
        val title = storedSong?.customTitle ?: storedSong?.title ?: song.title
        val artistText =
            storedSong?.customArtist?.takeIf(String::isNotBlank)
                ?: localSong
                    ?.orderedArtists
                    ?.joinToString(", ") { it.name }
                    ?.takeIf { it.isNotBlank() }
                ?: song.artists.joinToString(", ") { it.displayName }
        val albumText = storedSong?.albumName ?: localSong?.album?.title ?: song.album?.name
        val duration = storedSong?.duration?.takeIf { it >= 0 }?.toLong() ?: song.duration
        val durationText = (durationMs ?: duration?.times(1000))?.takeIf { it > 0 }?.let(::formatDuration)
        val thumbnail = storedSong?.thumbnailUrl ?: song.thumbnail
        val isExplicit = storedSong?.explicit ?: song.isExplicit
        val fileSize = runtimeResource?.contentLengthBytes ?: storedFormat?.contentLength?.takeIf { it > 0L }
        val loudnessDb = runtimeResource?.loudnessDb ?: storedFormat?.loudnessDb
        val details =
            buildList {
                title.takeIf { it.isNotBlank() }?.let { add(stringResource(Res.string.title) to it) }
                artistText.takeIf { it.isNotBlank() }?.let { add(stringResource(Res.string.artist) to it) }
                albumText?.takeIf { it.isNotBlank() }?.let { add(stringResource(Res.string.album) to it) }
                durationText?.let { add(stringResource(Res.string.duration) to it) }
                add(stringResource(Res.string.media_id) to song.id)
                add(stringResource(Res.string.explicit) to stringResource(if (isExplicit) Res.string.yes else Res.string.no))
                add(
                    stringResource(Res.string.source) to
                        if (song.isLocal) {
                            stringResource(Res.string.local_file)
                        } else {
                            runtimeResource?.let { streamSource(it) }
                                ?: stringResource(Res.string.youtube_music)
                        },
                )
                runtimeResource?.clientName?.takeIf { it.isNotBlank() && it != "unknown" }?.let {
                    add(
                        stringResource(Res.string.client) to it,
                    )
                }
                runtimeResource?.profileId?.takeIf { it.isNotBlank() && it != "unknown" }?.let {
                    add(
                        stringResource(Res.string.profile) to it,
                    )
                }
                (runtimeResource?.itag ?: storedFormat?.itag)?.let { add(stringResource(Res.string.itag) to it.toString()) }
                (runtimeResource?.mimeType ?: storedFormat?.mimeType)?.takeIf { it.isNotBlank() }?.let {
                    add(stringResource(Res.string.mime_type) to it)
                }
                (runtimeResource?.codecs ?: storedFormat?.codecs)?.takeIf { it.isNotBlank() }?.let {
                    add(stringResource(Res.string.codecs) to it)
                }
                (runtimeResource?.bitrate ?: storedFormat?.bitrate)?.takeIf { it > 0 }?.let {
                    add(stringResource(Res.string.bitrate) to stringResource(Res.string.bitrate_value, it / 1000))
                }
                (runtimeResource?.sampleRate ?: storedFormat?.sampleRate)?.takeIf { it > 0 }?.let {
                    add(stringResource(Res.string.sample_rate) to stringResource(Res.string.sample_rate_value, it))
                }
                loudnessDb?.let {
                    add(
                        stringResource(Res.string.loudness) to stringResource(Res.string.loudness_value, formatLoudness(it)),
                    )
                }
                if (runtimeResource != null && volume != null) {
                    add(
                        stringResource(Res.string.volume) to
                            "${numbers.number(
                                (volume * 100).roundToInt().coerceIn(0, 100).toLong(),
                            )}${stringResource(Res.string.percent_symbol)}",
                    )
                }
                fileSize?.takeIf { it > 0 }?.let { add(stringResource(Res.string.file_size) to formatFileSize(it)) }
                add(
                    stringResource(Res.string.detail_in_library) to
                        stringResource(
                            if (storedSong?.inLibrary != null || song.libraryAddToken != null ||
                                song.libraryRemoveToken != null
                            ) {
                                Res.string.yes
                            } else {
                                Res.string.no
                            },
                        ),
                )
                song.libraryAddToken?.let {
                    add(stringResource(Res.string.detail_add_token) to stringResource(Res.string.detail_available))
                }
                song.libraryRemoveToken?.let {
                    add(stringResource(Res.string.detail_remove_token) to stringResource(Res.string.detail_available))
                }
                runtimeResource?.let { resource ->
                    if (resource.videoWidth != null && resource.videoHeight != null) {
                        add(stringResource(Res.string.video_stats_resolution) to "${resource.videoWidth} × ${resource.videoHeight}")
                    }
                    resource.videoCodecs?.takeIf { it.isNotBlank() }?.let { add(stringResource(Res.string.video_stats_video_codec) to it) }
                }
            }

        val statistics =
            if (listeningStats?.playCount == 0) {
                emptyList()
            } else {
                listOf(
                    stringResource(Res.string.total_listening) to
                        listeningStats?.let {
                            pluralStringResource(Res.plurals.listening_times, it.playCount, numbers.number(it.playCount.toLong()))
                        },
                    stringResource(Res.string.total_time_listening) to listeningStats?.let { statisticsDuration(it.playTimeMs) },
                )
            }
        val information =
            buildList {
                fun addValue(
                    label: String?,
                    value: String?,
                    loading: Boolean,
                ) {
                    if (!value.isNullOrBlank() || loading) add(label to value?.takeIf { it.isNotBlank() })
                }
                val subscribers = parseAudienceCount(watchInformation?.subscriberCount)
                addValue(
                    stringResource(Res.string.subscribers).takeUnless { subscribers?.isCountOnly == false },
                    subscribers?.text,
                    watchInformationLoading,
                )
                addValue(
                    stringResource(Res.string.views),
                    (watchInformation?.viewCount ?: playerInformation?.viewCount)?.let(numbers::number),
                    playerInformationLoading || watchInformationLoading,
                )
                addValue(
                    stringResource(Res.string.likes),
                    (watchInformation?.likeCount ?: votes?.likes)?.let(numbers::number),
                    watchInformationLoading || votesLoading,
                )
                addValue(stringResource(Res.string.dislikes), votes?.dislikes?.let(numbers::number), votesLoading)
                addValue(stringResource(Res.string.upload_date), watchInformation?.uploadDate, watchInformationLoading)
                addValue(
                    stringResource(Res.string.artist),
                    watchInformation?.artist ?: playerInformation?.artist ?: artistText.takeIf { it.isNotBlank() },
                    playerInformationLoading || watchInformationLoading,
                )
                addValue(stringResource(Res.string.description), watchInformation?.description, watchInformationLoading)
            }
        val sections =
            listOf(
                Triple(stringResource(Res.string.statistics), MetrolistIcons.Outlined.BarChart, statistics),
                Triple(stringResource(Res.string.details), MetrolistIcons.Outlined.Info, details),
                Triple(stringResource(Res.string.about), MetrolistIcons.Outlined.Description, information),
            ).filter { it.third.isNotEmpty() }
        val scrollState = rememberScrollState()
        Box(modifier.fillMaxWidth()) {
            SelectionContainer {
                Column(modifier = Modifier.fillMaxWidth().verticalScrollWithDrag(scrollState).padding(16.dp)) {
                    SongDetailsHeader(title, artistText, thumbnail)
                    Spacer(Modifier.height(16.dp))
                    sections.forEachIndexed { index, (sectionTitle, icon, rows) ->
                        if (index > 0) Spacer(Modifier.height(4.dp))
                        SongDetailsSection(sectionTitle, icon, rows, index == 0, index == sections.lastIndex)
                    }
                }
            }
            if (isDesktop) {
                Box(Modifier.matchParentSize()) {
                    Scrollbar(scrollState, Modifier.align(Alignment.CenterEnd))
                }
            }
        }
    }
}

@Composable
private fun SongDetailsHeader(
    title: String,
    subtitle: String,
    thumbnail: String?,
) {
    Row(
        modifier =
            Modifier
                .fillMaxWidth()
                .padding(top = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier =
                Modifier
                    .size(64.dp)
                    .clip(RoundedCornerShape(14.dp))
                    .background(MaterialTheme.colorScheme.surfaceVariant),
        ) {
            if (thumbnail != null) {
                AsyncImage(
                    url = thumbnail,
                    contentDescription = null,
                    modifier = Modifier.fillMaxWidth(),
                    contentScale = ContentScale.Crop,
                )
            }
        }

        Spacer(modifier = Modifier.width(16.dp))

        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.playbackMarquee(),
            )
            Text(
                text = subtitle,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.playbackMarquee(),
            )
        }
    }
}

@Composable
private fun SongDetailsSection(
    title: String,
    icon: ImageVector,
    rows: List<Pair<String?, String?>>,
    first: Boolean,
    last: Boolean,
) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = segmentedGroupShape(first, last, pressed = false),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh),
    ) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                Icon(icon, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                Text(title, style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.primary)
            }
            Spacer(Modifier.height(4.dp))
            rows.forEach { (label, value) ->
                Column(Modifier.fillMaxWidth()) {
                    if (label != null) {
                        Text(label, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurface)
                    }
                    if (value == null) {
                        Box(
                            Modifier
                                .padding(top = 4.dp)
                                .width(120.dp)
                                .height(16.dp)
                                .loadingShimmer()
                                .background(MaterialTheme.colorScheme.surfaceContainerHighest, RoundedCornerShape(4.dp)),
                        )
                    } else {
                        Text(value, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
        }
    }
}

@Composable
private fun streamSource(resource: PlaybackResource): String =
    when {
        resource.profileId == "cached-audio" -> stringResource(Res.string.cached_audio)
        resource.url.startsWith("file:") -> stringResource(Res.string.local_file)
        else -> stringResource(Res.string.youtube_music)
    }
