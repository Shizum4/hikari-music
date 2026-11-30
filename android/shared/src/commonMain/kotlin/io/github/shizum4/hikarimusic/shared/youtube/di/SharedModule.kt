package io.github.shizum4.hikarimusic.shared.youtube.di

import com.metrolist.innertubex.InnerTube
import com.metrolist.innertubex.cipher.RemotePlayerConfigStore
import com.metrolist.innertubex.cipher.YouTubeCipherService
import com.metrolist.innertubex.extraction.InnerTubeExtractor
import com.metrolist.innertubex.extraction.StreamExtractor
import com.metrolist.innertubex.extraction.TokenProvider
import com.metrolist.innertubex.extraction.YtConfigParser
import com.metrolist.innertubex.extraction.YtConfigParserImpl
import com.metrolist.innertubex.extraction.strategy.ClientFallbackStrategy
import com.metrolist.innertubex.extraction.strategy.ClientHealthMonitor
import com.metrolist.innertubex.extraction.strategy.ContentAwareFallbackStrategy
import io.github.shizum4.hikarimusic.shared.BuildConfig
import io.github.shizum4.hikarimusic.shared.api.lyrics.AiModelCatalog
import io.github.shizum4.hikarimusic.shared.api.lyrics.LyprioLyricsProvider
import io.github.shizum4.hikarimusic.shared.api.lyrics.LyricsClient
import io.github.shizum4.hikarimusic.shared.api.lyrics.LyricsFetcher
import io.github.shizum4.hikarimusic.shared.api.lyrics.LyricsTranslationClient
import io.github.shizum4.hikarimusic.shared.api.lyrics.YouTubeLyricsApi
import io.github.shizum4.hikarimusic.shared.api.musicvideo.MusicVideoResolver
import io.github.shizum4.hikarimusic.shared.repository.LyricsRepository
import io.github.shizum4.hikarimusic.shared.soundcloud.SoundCloudSource
import io.github.shizum4.hikarimusic.shared.state.GlobalYouTube
import io.github.shizum4.hikarimusic.shared.youtube.logging.MetrolistInnerTubeLogger
import io.github.shizum4.hikarimusic.shared.youtube.lyrics.InnerTubeLyricsApi
import io.github.shizum4.hikarimusic.shared.youtube.playback.DefaultStreamResolver
import io.github.shizum4.hikarimusic.shared.youtube.playback.LocalAudioSource
import io.github.shizum4.hikarimusic.shared.youtube.playback.MetrolistPlayerConfigRepository
import io.github.shizum4.hikarimusic.shared.youtube.playback.PlatformTokenProvider
import io.github.shizum4.hikarimusic.shared.youtube.playback.StreamResolver
import io.github.shizum4.hikarimusic.shared.youtube.strategy.ClientHealthTracker
import kotlinx.serialization.json.Json
import org.koin.dsl.module

val sharedModule =
    module {
        single {
            Json {
                ignoreUnknownKeys = true
                encodeDefaults = true
            }
        }
        single { RemotePlayerConfigStore(get(), MetrolistPlayerConfigRepository, MetrolistInnerTubeLogger) }
        single<YtConfigParser> {
            YtConfigParserImpl(
                get(),
                get(),
                get(),
                MetrolistInnerTubeLogger,
                cipherService = get<YouTubeCipherService>(),
            )
        }

        single { ClientHealthTracker() }
        single<ClientHealthMonitor> { get<ClientHealthTracker>() }
        single<ClientFallbackStrategy> { ContentAwareFallbackStrategy(get()) }

        single { YouTubeCipherService(get(), get(), MetrolistInnerTubeLogger) }

        single<TokenProvider> { PlatformTokenProvider() }

        single<StreamExtractor> {
            InnerTubeExtractor(
                configParser = get(),
                cipherService = get<YouTubeCipherService>(),
                innerTube = get<InnerTube>(),
                fallbackStrategy = get(),
                tokenProvider = get<TokenProvider>(),
                clientHealthMonitor = get(),
                logger = MetrolistInnerTubeLogger,
            )
        }

        single<StreamResolver> {
            DefaultStreamResolver(
                extractor = get(),
                innerTube = get(),
                tokenProvider = getOrNull(),
                clientHealthTracker = get(),
                playerConfigRefresh = { get<YouTubeCipherService>().refreshAfterStreamRejection() },
                musicVideoResolver = get(),
                localAudioSource = getOrNull<LocalAudioSource>(),
                soundCloudSource = getOrNull<SoundCloudSource>(),
            )
        }

        single<MusicVideoResolver> { MusicVideoResolver() }

        single { GlobalYouTube.repository }
        single<YouTubeLyricsApi> { InnerTubeLyricsApi(get()) }
        single {
            LyricsClient(
                httpClient = get(),
                youtubeLyricsApi = get(),
                lyprioLyricsProvider =
                    LyprioLyricsProvider.createOrNull(
                        httpClient = get(),
                        baseUrl = BuildConfig.LYPRIO_BASE_URL,
                        signingKeyBase64 = BuildConfig.LYPRIO_HMAC_KEY,
                        allowInsecureHttp = BuildConfig.DEBUG,
                    ),
            )
        }
        single<LyricsFetcher> { get<LyricsClient>() }
        single { LyricsTranslationClient(get(), get()) }
        single { AiModelCatalog(get()) }
        single {
            LyricsRepository(
                lyricsClient = get(),
                lyricsTranslationClient = get(),
                aiModelCatalog = get(),
                databaseDao = getOrNull(),
                youtubeLyricsApi = get(),
            )
        }
    }
