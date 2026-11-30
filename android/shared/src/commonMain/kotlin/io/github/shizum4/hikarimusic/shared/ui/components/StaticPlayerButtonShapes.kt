package io.github.shizum4.hikarimusic.shared.ui.components

import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.ToggleButtonShapes
import io.github.shizum4.hikarimusic.shared.ui.player.asStaticShape

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
internal fun ToggleButtonShapes.withStaticCorners(): ToggleButtonShapes =
    copy(
        shape = shape.asStaticShape(),
        pressedShape = pressedShape.asStaticShape(),
        checkedShape = checkedShape.asStaticShape(),
    )
