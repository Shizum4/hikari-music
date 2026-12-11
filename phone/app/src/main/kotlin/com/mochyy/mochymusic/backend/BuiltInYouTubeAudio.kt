package com.mochyy.mochymusic.backend

import com.metrolist.innertubex.InnerTube
import com.metrolist.innertubex.cipher.PlayerConfigRepository
import com.metrolist.innertubex.cipher.RemotePlayerConfigStore
import com.metrolist.innertubex.cipher.YouTubeCipherService
import com.metrolist.innertubex.extraction.AudioQuality
import com.metrolist.innertubex.extraction.ContentHints
import com.metrolist.innertubex.extraction.InnerTubeExtractor
import com.metrolist.innertubex.extraction.YtConfigParserImpl
import com.metrolist.innertubex.extraction.generateClientPlaybackNonce
import com.metrolist.innertubex.models.YouTubeLocale
import com.mochyy.mochymusic.module.catalog.BackendAudioStream
import com.mochyy.mochymusic.module.catalog.CatalogLocale
import com.mochyy.mochymusic.utils.AppProxy
import io.ktor.client.HttpClient
import io.ktor.client.engine.okhttp.OkHttp
import io.ktor.client.plugins.contentnegotiation.ContentNegotiation
import io.ktor.serialization.kotlinx.json.json
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.Json
import java.io.IOException

internal object BuiltInYouTubeAudio {
    private val http by lazy {
        HttpClient(OkHttp) {
            install(ContentNegotiation) {
                json(Json { ignoreUnknownKeys = true; explicitNulls = false; encodeDefaults = true })
            }
            engine { preconfigured = AppProxy.sharedClient }
        }
    }
    private val innerTube by lazy { InnerTube(http) }
    private val extractor by lazy {
        val configs = RemotePlayerConfigStore(http, PlayerConfigRepository.disabled())
        val cipher = YouTubeCipherService(http, configs)
        InnerTubeExtractor(
            configParser = YtConfigParserImpl(http, innerTube, configs, cipherService = cipher),
            cipherService = cipher,
            innerTube = innerTube,
        )
    }

    @OptIn(kotlin.time.ExperimentalTime::class)
    suspend fun resolve(
        videoId: String,
        locale: CatalogLocale,
        quality: String,
        networkMetered: Boolean,
        preferMp4: Boolean,
    ): BackendAudioStream {
        require(videoId.matches(Regex("[A-Za-z0-9_-]{11}"))) { "Invalid YouTube Music track ID" }
        val nextLocale = YouTubeLocale(locale.gl, locale.hl)
        if (innerTube.locale != nextLocale) innerTube.locale = nextLocale
        val audioQuality = when {
            preferMp4 || quality == "MEDIUM" -> AudioQuality.MP4
            quality == "LOW" -> AudioQuality.LOW
            quality == "AUTO" && networkMetered -> AudioQuality.MP4
            else -> AudioQuality.HIGH
        }
        val stream = withTimeoutOrNull(20_000) {
            extractor.extract(
                videoId = videoId,
                hints = ContentHints().withStreamCapabilities(
                    allowHls = false, allowSabr = false, allowBoundedRange = false,
                ),
                excludedClients = emptySet(),
                audioQuality = audioQuality,
                clientPlaybackNonce = generateClientPlaybackNonce(),
            )
        } ?: throw IOException("YouTube Music audio lookup timed out")
        if (stream.audioUrl.isBlank() || stream.sabrBootstrap != null) {
            throw IOException("YouTube Music has no playable audio for this track")
        }
        val mimeType = stream.mimeType ?: "audio/mp4"
        val metadata = stream.mediaMetadata
        return BackendAudioStream(
            streamUrl = stream.audioUrl,
            itag = stream.itag,
            mimeType = stream.codecs?.let { "$mimeType; codecs=\"$it\"" } ?: mimeType,
            bitrate = stream.bitrate ?: 0,
            sampleRate = stream.sampleRate,
            contentLength = stream.contentLengthBytes,
            loudnessDb = stream.loudnessDb,
            perceptualLoudnessDb = stream.perceptualLoudnessDb,
            durationSec = metadata?.durationSeconds?.toInt(),
            expiresInSeconds = stream.expiresAt?.let {
                ((it.toEpochMilliseconds() - System.currentTimeMillis()) / 1000).coerceIn(1, 21_600).toInt()
            } ?: 300,
            clientName = stream.clientName,
            headers = stream.headers,
            title = metadata?.title,
            author = metadata?.author,
            thumbnailUrl = metadata?.thumbnails?.lastOrNull()?.url,
        )
    }
}
