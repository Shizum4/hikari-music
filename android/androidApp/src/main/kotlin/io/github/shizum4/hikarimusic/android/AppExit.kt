package io.github.shizum4.hikarimusic.android

import android.app.Activity
import io.github.shizum4.hikarimusic.android.utils.isAndroidTv
import io.github.shizum4.hikarimusic.shared.settings.Settings

internal fun Activity.exitApp() {
    if (isAndroidTv() && Settings.shared.stopMusicOnTaskClear) {
        // TV has no recents gesture; a confirmed root Back exit removes the task instead.
        finishAndRemoveTask()
    } else {
        finish()
    }
}
