package io.github.shizum4.hikarimusic.android.ui.utils

import android.content.Context
import android.widget.Toast
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.soundcloud_share_unavailable
import io.github.shizum4.hikarimusic.shared.utils.ShareUrls
import org.jetbrains.compose.resources.getString

internal suspend fun Context.resolveMediaLink(id: String, youtube: () -> String): String? {
    val url = ShareUrls.resolveMedia(id, youtube)
    if (url == null) {
        Toast.makeText(this, getString(Res.string.soundcloud_share_unavailable), Toast.LENGTH_SHORT).show()
    }
    return url
}
