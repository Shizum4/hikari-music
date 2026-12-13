package com.mochyy.mochymusic.utils

import android.content.Context
import android.net.Uri
import coil3.intercept.Interceptor
import coil3.request.ImageResult
import coil3.request.SuccessResult
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okio.ByteString.Companion.encodeUtf8

/** Offline cover files saved by Hikari before the Mochy port. */
internal class HikariDownloadArtwork(context: Context) : Interceptor {
    private val directory = context.filesDir.resolve("downloaded-artwork")
    private val hasRetainedArtwork by lazy { directory.isDirectory }
    private val googleSize = Regex("=(?:s[0-9]+|w[0-9]+(?:-[^-?#=]+)*-h[0-9]+)([^?#]*)$")
    private val videoPath = Regex("^/(vi|vi_webp)/([^/]+)/")

    override suspend fun intercept(chain: Interceptor.Chain): ImageResult {
        val request = chain.request
        val url = request.data as? String ?: return chain.proceed()
        if (!request.diskCachePolicy.readEnabled || !url.startsWith("https://") || !hasRetainedArtwork) return chain.proceed()
        val file = withContext(Dispatchers.IO) {
            keys(url).firstNotNullOfOrNull { key ->
                directory.resolve(key.encodeUtf8().sha256().hex() + ".png").takeIf { it.length() > 0 }
            }
        } ?: return chain.proceed()
        val local = request.newBuilder().data(file)
            .memoryCacheKey(null as String?).diskCacheKey(null).build()
        val result = chain.withRequest(local).proceed()
        return if (result is SuccessResult) result.copy(request = request) else chain.proceed()
    }

    private fun keys(url: String): Set<String> {
        val clean = url.substringBefore('#')
        val uri = Uri.parse(clean)
        val host = uri.host.orEmpty()
        if (host.endsWith(".ytimg.com")) {
            val id = videoPath.find(uri.path.orEmpty())?.groupValues?.get(2)
            if (id != null) {
                val base = "https://i.ytimg.com/vi/$id"
                return setOf("$base/mqdefault.jpg", clean, "$base/maxresdefault.jpg", "$base/hqdefault.jpg")
            }
        }
        if (host.endsWith(".googleusercontent.com") || host.endsWith(".ggpht.com")) {
            val path = clean.substringBefore('?')
            val sizeSuffix = googleSize.find(path)
            val base = if (sizeSuffix == null) path else path.substring(0, sizeSuffix.range.first)
            val flags = sizeSuffix?.groupValues?.get(1).orEmpty()
            return buildSet {
                add(base)
                add(clean)
                for (size in listOf(1200, 2400)) {
                    add("$base=s$size$flags")
                    add("$base=w$size-h$size$flags")
                }
            }
        }
        return setOf(clean)
    }
}
