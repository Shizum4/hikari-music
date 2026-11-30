package io.github.shizum4.hikarimusic.shared.utils

// Hikari Music sends no crash reports: the inherited Sentry project is not ours. This hides the
// onboarding page and the privacy toggle; every build links the no-op reporters.
@Suppress("UNUSED_PARAMETER", "FunctionOnlyReturningConstant")
fun isCrashReportingAvailable(appVersion: String = ""): Boolean = false
