package io.github.shizum4.hikarimusic.android

import androidx.compose.runtime.ProvidableCompositionLocal
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.shizum4.hikarimusic.shared.listentogether.ListenTogetherManager
import io.github.shizum4.hikarimusic.shared.model.SongItem

val LocalMiniPlayerBottomInset: ProvidableCompositionLocal<Dp> = compositionLocalOf { 0.dp }

val LocalPlayerExpanded: ProvidableCompositionLocal<Boolean> = compositionLocalOf { false }

val LocalPlayerExpandedOrExpanding: ProvidableCompositionLocal<Boolean> = compositionLocalOf { false }

val LocalListenTogetherManager: ProvidableCompositionLocal<ListenTogetherManager?> = compositionLocalOf { null }

val LocalPlaylistAdder: ProvidableCompositionLocal<(List<SongItem>) -> Unit> =
    compositionLocalOf { error("LocalPlaylistAdder was not provided") }
