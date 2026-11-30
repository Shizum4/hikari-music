package io.github.shizum4.hikarimusic.android.onboarding

import androidx.compose.ui.graphics.vector.ImageVector

internal enum class OnboardingDestination {
    HOME,
    BACKUP_RESTORE,
}

internal data class OnboardingAccount(
    val service: String,
    val displayName: String,
    val imageUrl: String?,
    val fallbackIcon: ImageVector,
    val fetchLastFmImage: Boolean = false,
)
