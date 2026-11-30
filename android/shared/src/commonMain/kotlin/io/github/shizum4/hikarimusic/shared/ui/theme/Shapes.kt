/**
 * Metrolist Project (C) 2026
 * Licensed under GPL-3.0 | See git history for contributors
 */

package io.github.shizum4.hikarimusic.shared.ui.theme

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.shizum4.hikarimusic.shared.settings.Settings

// Hikari's shapes (Theme.kt and Components.kt): menus 16, cards 18, sheets and dialogs 24,
// song covers 6 small and 24 when big, thumbnails 12.
val MetrolistShapes = HikariShapes

object ComponentShapes {
    val CardShape = RoundedCornerShape(18.dp)
    val BottomSheetShape = RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp)
    val SmallThumbnailShape get() = RoundedCornerShape(6.dp)
    val ThumbnailShape get() = RoundedCornerShape(12.dp)
    val AlbumArtShape get() = RoundedCornerShape(24.dp)
    val MenuExteriorShape = RoundedCornerShape(24.dp)
    val MenuGroupShape = RoundedCornerShape(24.dp)
    val MenuItemShape = RoundedCornerShape(6.dp)
    val SearchExteriorCornerRadius = 20.dp
    val SearchItemCornerRadius = 6.dp
}

fun <T> uiEnhanced(
    legacy: T,
    enhanced: T,
): T = if (Settings.shared.uiEnhancements) enhanced else legacy

fun gridCellShape(): RoundedCornerShape = RoundedCornerShape(12.dp)

fun gridCellInset(): Dp = uiEnhanced(1.dp, 4.dp)
