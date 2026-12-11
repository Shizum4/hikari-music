
package io.github.shizum4.hikarimusic.shared.ui.theme

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

val HikariAccent = Color(0xFFFFBB80)

private val hikariDark =
    darkColorScheme(
        primary = Color(0xFFF1F1F1),
        onPrimary = Color(0xFF171413),
        secondary = Color(0xFFFFBB80),
        onSecondary = Color(0xFF171413),
        secondaryContainer = Color(0x2E2DD4BF),
        onSecondaryContainer = Color(0xFFF1F1F1),
        background = Color(0xFF171413),
        onBackground = Color(0xFFF1F1F1),
        surface = Color(0xFF171413),
        onSurface = Color(0xFFF1F1F1),
        surfaceVariant = Color(0xFF232428),
        onSurfaceVariant = Color(0xFFA7ABB2),
        surfaceContainerLowest = Color(0xFF171413),
        surfaceContainerLow = Color(0xFF16171A),
        surfaceContainer = Color(0xFF1C1D20),
        surfaceContainerHigh = Color(0xFF2B2D31),
        surfaceContainerHighest = Color(0xFF303237),
        outline = Color(0xFF2A2C30),
        outlineVariant = Color(0xFF2A2C30),
        error = Color(0xFFFF4E45),
    )

val HikariColorScheme: ColorScheme =
    hikariDark.copy(
        background = Color.Black,
        surface = Color.Black,
        surfaceContainerLowest = Color.Black,
        surfaceContainerLow = Color(0xFF0B0B0C),
        surfaceVariant = Color(0xFF1C1D20),
        surfaceContainer = Color(0xFF141517),
        surfaceContainerHigh = Color(0xFF232428),
        secondary = HikariAccent,
        onSecondary = Color(0xFF171413),
        secondaryContainer = HikariAccent.copy(alpha = 0.18f),
        onSecondaryContainer = HikariAccent,
        surfaceDim = Color.Black,
        surfaceBright = Color(0xFF232428),
        primaryContainer = Color(0xFF232428),
        onPrimaryContainer = Color(0xFFF1F1F1),
        tertiary = HikariAccent,
        onTertiary = Color(0xFF171413),
        tertiaryContainer = HikariAccent.copy(alpha = 0.18f),
        onTertiaryContainer = HikariAccent,
        inverseSurface = Color(0xFFF1F1F1),
        inverseOnSurface = Color(0xFF171413),
        inversePrimary = Color(0xFF171413),
        surfaceTint = Color.Transparent,
        scrim = Color.Black,
    )

val HikariShapes =
    Shapes(
        extraSmall = RoundedCornerShape(12.dp),
        small = RoundedCornerShape(14.dp),
        medium = RoundedCornerShape(18.dp),
        large = RoundedCornerShape(24.dp),
        extraLarge = RoundedCornerShape(24.dp),
    )

fun hikariTypography(f: FontFamily?): Typography {
    val d = Typography()

    fun TextStyle.f() = if (f != null) copy(fontFamily = f) else this
    val bold = FontWeight.Bold
    val medium = FontWeight.Medium
    return Typography(
        displayLarge = d.displayLarge.f(),
        displayMedium = d.displayMedium.f(),
        displaySmall = d.displaySmall.f(),
        headlineLarge = d.headlineLarge.copy(fontWeight = bold, letterSpacing = 0.sp).f(),
        headlineMedium = d.headlineMedium.copy(fontWeight = bold, letterSpacing = 0.sp).f(),
        headlineSmall = d.headlineSmall.copy(fontWeight = bold, letterSpacing = 0.sp).f(),
        titleLarge = TextStyle(fontSize = 20.sp, fontWeight = bold, lineHeight = 28.sp, letterSpacing = 0.sp).f(),
        titleMedium = TextStyle(fontSize = 16.sp, fontWeight = medium, lineHeight = 22.sp, letterSpacing = 0.sp).f(),
        titleSmall = TextStyle(fontSize = 14.sp, fontWeight = medium, lineHeight = 20.sp, letterSpacing = 0.sp).f(),
        bodyLarge = TextStyle(fontSize = 16.sp, lineHeight = 24.sp, letterSpacing = 0.sp).f(),
        bodyMedium = TextStyle(fontSize = 14.sp, lineHeight = 20.sp, letterSpacing = 0.sp).f(),
        bodySmall = TextStyle(fontSize = 12.sp, lineHeight = 17.sp, letterSpacing = 0.sp).f(),
        labelLarge = TextStyle(fontSize = 14.sp, fontWeight = medium, lineHeight = 20.sp, letterSpacing = 0.sp).f(),
        labelMedium = TextStyle(fontSize = 12.sp, fontWeight = medium, lineHeight = 16.sp, letterSpacing = 0.sp).f(),
        labelSmall = TextStyle(fontSize = 11.sp, fontWeight = medium, lineHeight = 14.sp, letterSpacing = 0.sp).f(),
    )
}
