
package io.github.shizum4.hikarimusic.shared.network

import io.github.shizum4.hikarimusic.shared.settings.Settings
import okhttp3.Interceptor
import okhttp3.Protocol
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody

private val WRITE_PATHS =
    listOf(
        "/youtubei/v1/like/",
        "/youtubei/v1/browse/edit_playlist",
        "/youtubei/v1/playlist/create",
        "/youtubei/v1/playlist/delete",
        "/youtubei/v1/subscription/",
        "/youtubei/v1/feedback",
        "/youtubei/v1/music/delete_privately_owned_entity",
        "/youtubei/v1/account/set_setting",
        "/youtubei/v1/notification/",
        "/api/stats/",
    )

internal fun isYouTubeAccountWrite(
    host: String,
    path: String,
): Boolean = (host == "youtube.com" || host.endsWith(".youtube.com")) && WRITE_PATHS.any { path.startsWith(it) }

internal object YouTubeWriteGuard : Interceptor {
    override fun intercept(chain: Interceptor.Chain): Response {
        val request = chain.request()
        val settings = runCatching { Settings.shared }.getOrNull()
        val blocked =
            settings != null && settings.hasYouTubeAccount && !settings.youTubeWritesAllowed &&
                isYouTubeAccountWrite(request.url.host, request.url.encodedPath)
        if (!blocked) return chain.proceed(request)
        return Response
            .Builder()
            .request(request)
            .protocol(Protocol.HTTP_1_1)
            .code(403)
            .message("Blocked: this YouTube account is read-only in Hikari Music")
            .body("{}".toByteArray().toResponseBody())
            .build()
    }
}
