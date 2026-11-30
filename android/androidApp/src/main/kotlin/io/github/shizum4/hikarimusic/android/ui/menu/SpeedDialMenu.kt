package io.github.shizum4.hikarimusic.android.ui.menu

import androidx.compose.runtime.Composable
import io.github.shizum4.hikarimusic.shared.db.MusicDatabase
import io.github.shizum4.hikarimusic.shared.model.YTItem
import io.github.shizum4.hikarimusic.shared.ui.menu.SpeedDialToggle
import org.koin.compose.koinInject
import io.github.shizum4.hikarimusic.shared.ui.menu.rememberSpeedDialToggle as rememberSharedSpeedDialToggle

@Composable
internal fun rememberSpeedDialToggle(item: YTItem): SpeedDialToggle = rememberSharedSpeedDialToggle(item, koinInject<MusicDatabase>())
