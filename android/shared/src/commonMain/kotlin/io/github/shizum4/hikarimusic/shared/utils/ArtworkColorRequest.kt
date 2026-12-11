package io.github.shizum4.hikarimusic.shared.utils

import coil3.request.ImageRequest
import coil3.size.Precision

fun ImageRequest.Builder.artworkColors(url: String): ImageRequest.Builder {
    val source = artworkColorSourceUrl(url)
    return data(source)
        .size(128, 128)
        .precision(Precision.EXACT)
        .memoryCacheKey("artwork-colors:$source")
        .diskCacheKey(source)
}
