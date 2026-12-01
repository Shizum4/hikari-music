package io.github.shizum4.hikarimusic.shared.network

import io.github.shizum4.hikarimusic.shared.youtube.playback.ExtractionHttpCooldown
import io.github.shizum4.hikarimusic.shared.youtube.playback.PlaybackEventKind
import io.github.shizum4.hikarimusic.shared.youtube.playback.PlaybackEventLog
import io.ktor.client.HttpClient
import io.ktor.client.engine.HttpClientEngine
import io.ktor.client.engine.okhttp.OkHttp
import io.ktor.client.plugins.HttpTimeout
import io.ktor.client.plugins.compression.ContentEncoding
import io.ktor.client.plugins.contentnegotiation.ContentNegotiation
import io.ktor.client.plugins.websocket.WebSockets
import io.ktor.serialization.kotlinx.json.json
import kotlinx.serialization.json.Json
import okhttp3.Call
import okhttp3.ConnectionPool
import okhttp3.EventListener
import okhttp3.OkHttpClient
import java.io.IOException
import java.io.InterruptedIOException
import java.net.SocketTimeoutException
import java.util.concurrent.TimeUnit

actual val sharedHttpTransportHandlesFailures = true

actual fun Throwable.isHttpTransportException(): Boolean = this is IOException

val sharedOkHttpClient: OkHttpClient by lazy {
    OkHttpClient
        .Builder()
        .proxySelector(youtubeProxySelector)
        .connectionPool(ConnectionPool(10, 5, TimeUnit.MINUTES))
        .addInterceptor(YouTubeWriteGuard)
        .eventListenerFactory {
            object : EventListener() {
                override fun callFailed(
                    call: Call,
                    ioe: IOException,
                ) {
                    if (!shouldLogHttpCallFailure(call.isCanceled(), ioe)) return
                    PlaybackEventLog.error(
                        PlaybackEventKind.NETWORK,
                        "HttpClient",
                        "HTTP call failed for ${call.request().url.host}",
                        ioe,
                    )
                }
            }
        }.build()
}

internal fun shouldLogHttpCallFailure(
    callWasCanceled: Boolean,
    error: IOException,
): Boolean =
    !callWasCanceled ||
        error is SocketTimeoutException ||
        (error is InterruptedIOException && error.message == "timeout")

internal expect fun apiOkHttpClient(): OkHttpClient

/** Share the Ktor engine; closing a client-owned engine would shut down the shared OkHttp dispatcher. */
val sharedHttpEngine: HttpClientEngine by lazy {
    OkHttp.create { preconfigured = apiOkHttpClient() }
}

actual fun createHttpClient(): HttpClient =
    HttpClient(sharedHttpEngine) {
        install(HttpFailureLog) { transportHandledByEngine = true }
        install(ExtractionHttpCooldown)
        install(ContentNegotiation) {
            json(
                Json {
                    ignoreUnknownKeys = true
                    explicitNulls = false
                },
            )
        }
        install(WebSockets)
        install(ContentEncoding) {
            gzip(0.9F)
            deflate(0.8F)
        }
        install(HttpTimeout) {
            requestTimeoutMillis = 30_000
            connectTimeoutMillis = 15_000
            socketTimeoutMillis = 30_000
        }
        expectSuccess = false
    }

// Selective proxy for YouTube traffic: routes only YouTube/Googlevideo requests through
// the configured proxy (e.g. a novpn-slice proxy on the PC) so downloads work on VPN-blocked
// networks without bypassing the VPN for other traffic.
internal val youtubeProxySelector: java.net.ProxySelector by lazy {
    object : java.net.ProxySelector() {
        private val proxy: java.net.Proxy by lazy {
            val host = System.getProperty("hikari.youtube.proxy.host") ?: "100.116.121.87"
            val port = (System.getProperty("hikari.youtube.proxy.port") ?: "8888").toIntOrNull() ?: 8888
            java.net.Proxy(java.net.Proxy.Type.HTTP, java.net.InetSocketAddress(host, port))
        }
        override fun select(uri: java.net.URI): List<java.net.Proxy> {
            val host = uri.host?.lowercase().orEmpty()
            return if (host.contains("youtube.com") || host.contains("googlevideo.com") || host.contains("ytimg.com") || host.contains("googleapis.com")) {
                listOf(proxy)
            } else {
                listOf(java.net.Proxy.NO_PROXY)
            }
        }
        override fun connectFailed(uri: java.net.URI, sa: java.net.SocketAddress, ioe: java.io.IOException) {
            // fall back handled by caller
        }
    }
}
