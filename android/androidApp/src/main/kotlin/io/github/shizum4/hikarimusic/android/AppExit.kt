package io.github.shizum4.hikarimusic.android

import android.app.Activity
import io.github.shizum4.hikarimusic.android.utils.isAndroidTv
import io.github.shizum4.hikarimusic.shared.settings.Settings

internal fun Activity.exitApp() {
    if (isAndroidTv() && Settings.shared.stopMusicOnTaskClear) {
        finishAndRemoveTask()
    } else {
        finish()
    }
}
