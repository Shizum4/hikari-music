package io.github.shizum4.hikarimusic.android.ui.screens

import android.app.Activity
import android.os.Bundle
import io.github.shizum4.hikarimusic.android.utils.CrashHandler

class CrashLogsActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        startActivity(CrashHandler.logsIntent(this))
        finish()
    }
}
