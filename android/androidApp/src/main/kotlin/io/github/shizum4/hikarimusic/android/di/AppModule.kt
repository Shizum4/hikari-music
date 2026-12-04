package io.github.shizum4.hikarimusic.android.di

import io.github.shizum4.hikarimusic.shared.spotify.SpotifySearchSource
import io.github.shizum4.hikarimusic.android.spotify.SpotifyPlayback
import coil3.ImageLoader
import coil3.imageLoader
import io.github.shizum4.hikarimusic.android.playback.AudioCacheManager
import io.github.shizum4.hikarimusic.android.playback.ExoPlaybackBenchmarkPlayer
import io.github.shizum4.hikarimusic.android.playback.PlayerConnection
import io.github.shizum4.hikarimusic.android.playback.SongDownloadManager
import io.github.shizum4.hikarimusic.android.profiles.HikariLibrary
import io.github.shizum4.hikarimusic.android.soundcloud.NewPipeSoundCloud
import io.github.shizum4.hikarimusic.android.sync.HubSync
import io.github.shizum4.hikarimusic.android.sync.HubConnect
import io.github.shizum4.hikarimusic.android.widget.HikariWidgetManager
import io.github.shizum4.hikarimusic.android.widget.PlaylistWidgetManager
import com.metrolist.innertubex.InnerTube
import com.metrolist.innertubex.cipher.RemotePlayerConfigStore
import com.metrolist.innertubex.cipher.YouTubeCipherService
import com.metrolist.innertubex.extraction.InnerTubeExtractor
import com.metrolist.innertubex.extraction.TokenProvider
import com.metrolist.innertubex.extraction.YtConfigParserImpl
import com.metrolist.innertubex.extraction.strategy.ContentAwareFallbackStrategy
import io.github.shizum4.hikarimusic.shared.api.YouTubeRepository
import io.github.shizum4.hikarimusic.shared.api.musicvideo.MusicVideoResolver
import io.github.shizum4.hikarimusic.shared.db.MusicDatabase
import io.github.shizum4.hikarimusic.shared.db.daos.DatabaseDao
import io.github.shizum4.hikarimusic.shared.db.entities.toSongItem
import io.github.shizum4.hikarimusic.shared.db.getDatabaseBuilder
import io.github.shizum4.hikarimusic.shared.soundcloud.SoundCloudSource
import io.github.shizum4.hikarimusic.shared.youtube.benchmark.PlaybackBenchmarkEnvironment
import io.github.shizum4.hikarimusic.shared.youtube.benchmark.PlaybackBenchmarkRunner
import io.github.shizum4.hikarimusic.shared.youtube.logging.HikariInnerTubeLogger
import io.github.shizum4.hikarimusic.shared.youtube.playback.DefaultStreamResolver
import io.github.shizum4.hikarimusic.shared.youtube.playback.LocalAudioSource
import io.github.shizum4.hikarimusic.shared.youtube.strategy.ClientHealthTracker
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.runBlocking
import org.koin.android.ext.koin.androidContext
import org.koin.dsl.module

val appModule =
    module {
        single<CoroutineScope> {
            CoroutineScope(SupervisorJob() + Dispatchers.Default)
        }

        single<MusicDatabase> {
            getDatabaseBuilder(androidContext()).build()
        }

        single<DatabaseDao> {
            get<MusicDatabase>().dao()
        }

        single<AudioCacheManager> {
            AudioCacheManager(
                context = androidContext(),
                database = get(),
            )
        }

        single<LocalAudioSource> {
            LocalAudioSource { id, song ->
                val storedSong = song ?: get<MusicDatabase>().dao().getSongById(id)?.toSongItem()
                storedSong?.let { get<AudioCacheManager>().getCachedPlaybackResource(it) }
            }
        }

        single<SongDownloadManager> {
            SongDownloadManager(
                context = androidContext(),
                audioCacheManager = get(),
                database = get(),
            )
        }

        single<SoundCloudSource> { NewPipeSoundCloud() }
        single { SpotifyPlayback(androidContext()) }
        single<SpotifySearchSource> { get<SpotifyPlayback>() }

        single { HikariLibrary(get(), get()) }
        single {
            val spotify = get<SpotifyPlayback>()
            HubSync(androidContext(), get(), get()) { spotify.fullAccount }
        }
        single { HubConnect(androidContext(), get()) }

        single<ImageLoader> {
            androidContext().imageLoader
        }

        single<PlayerConnection> {
            PlayerConnection(
                context = androidContext(),
                scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate),
            )
        }

        single<PlaylistWidgetManager> {
            PlaylistWidgetManager(
                context = androidContext(),
                database = get(),
                applicationScope = get(),
                imageLoader = get(),
            )
        }

        single<HikariWidgetManager> {
            HikariWidgetManager(
                context = androidContext(),
                playlistWidgetManager = get(),
                imageLoader = get(),
            )
        }

        single {
            val innerTube = get<InnerTube>()
            val tokenProvider = get<TokenProvider>()
            val cipherService = get<YouTubeCipherService>()
            val musicVideoResolver = get<MusicVideoResolver>()
            PlaybackBenchmarkRunner(
                environmentFor = { anonymousSession ->
                    val benchmarkHealthTracker = ClientHealthTracker(persistenceEnabled = false)
                    val benchmarkInnerTube = innerTube.createIsolatedSession(includeAccount = !anonymousSession)
                    val benchmarkExtractor =
                        InnerTubeExtractor(
                            configParser =
                                YtConfigParserImpl(
                                    innerTube.httpClient,
                                    benchmarkInnerTube,
                                    get<RemotePlayerConfigStore>(),
                                    HikariInnerTubeLogger,
                                    cipherService = cipherService,
                                ),
                            cipherService = cipherService,
                            innerTube = benchmarkInnerTube,
                            fallbackStrategy = ContentAwareFallbackStrategy(benchmarkHealthTracker),
                            tokenProvider = tokenProvider,
                            clientHealthMonitor = benchmarkHealthTracker,
                            logger = HikariInnerTubeLogger,
                        )
                    PlaybackBenchmarkEnvironment(
                        httpClient = benchmarkInnerTube.httpClient,
                        youtubeRepository = YouTubeRepository(benchmarkInnerTube),
                        // The runner calls this off the main thread; ExoPlayer must be created and configured on main.
                        playerFactory = { runBlocking(Dispatchers.Main) { ExoPlaybackBenchmarkPlayer(androidContext()) } },
                        resolverFor = {
                            DefaultStreamResolver(
                                extractor = benchmarkExtractor,
                                innerTube = benchmarkInnerTube,
                                tokenProvider = tokenProvider,
                                clientHealthTracker = benchmarkHealthTracker,
                                playerConfigRefresh = { cipherService.refreshAfterStreamRejection() },
                                musicVideoResolver = musicVideoResolver,
                            )
                        },
                    )
                },
            )
        }

        includes(viewModelsModule)
    }
