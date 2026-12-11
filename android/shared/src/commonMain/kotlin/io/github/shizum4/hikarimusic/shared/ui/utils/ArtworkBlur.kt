package io.github.shizum4.hikarimusic.shared.ui.utils

import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp

expect fun Modifier.artworkBlur(
    radius: Dp,
    backgroundColor: Color,
): Modifier
