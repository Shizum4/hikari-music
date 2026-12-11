package io.github.shizum4.hikarimusic.shared.update

const val NIGHTLY_TAG = "nightly"
const val UPDATE_CHANNEL_STABLE = "stable"
const val UPDATE_CHANNEL_NIGHTLY = "nightly"

fun nightlyBuildCommit(version: String): String? =
    version.substringAfter('+', "").takeIf { commit -> commit.length >= 7 && commit.all { it in '0'..'9' || it in 'a'..'f' } }

fun followsNightlyUpdates(
    channel: String,
    currentVersion: String,
): Boolean =
    when (channel) {
        UPDATE_CHANNEL_NIGHTLY -> true
        UPDATE_CHANNEL_STABLE -> false
        else -> nightlyBuildCommit(currentVersion) != null
    }

data class NightlyCheck(
    val available: Boolean,
    val installedDigest: String,
)

fun checkNightly(
    currentVersion: String,
    targetCommit: String?,
    assetDigest: String?,
    installedDigest: String,
): NightlyCheck {
    val commit = nightlyBuildCommit(currentVersion)
    return when {
        assetDigest.isNullOrBlank() || assetDigest == installedDigest -> NightlyCheck(false, installedDigest)
        commit != null && targetCommit?.startsWith(commit) == true -> NightlyCheck(false, assetDigest)
        else -> NightlyCheck(true, installedDigest)
    }
}
