package io.github.shizum4.hikarimusic.shared.listentogether

import io.ktor.http.Url

private val roomCodePattern = Regex("^[A-Za-z0-9]{8}$")

fun parseListenTogetherInvitation(value: String): String? {
    val uri = runCatching { Url(value) }.getOrNull() ?: return null
    val code =
        when {
            uri.protocol.name == "hikarimusic" && uri.host == "listen-together" -> uri.encodedPath.trim('/')

            else -> null
        }
    return code?.takeIf(roomCodePattern::matches)?.uppercase()
}
