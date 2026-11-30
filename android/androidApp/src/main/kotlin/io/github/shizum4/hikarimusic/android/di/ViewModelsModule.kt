package io.github.shizum4.hikarimusic.android.di

import android.app.Application
import io.github.shizum4.hikarimusic.android.R
import io.github.shizum4.hikarimusic.android.data.PlayHistoryRepository
import io.github.shizum4.hikarimusic.android.playback.AndroidPlayerPlatformServices
import io.github.shizum4.hikarimusic.android.playback.PlayerConnection
import io.github.shizum4.hikarimusic.android.viewmodels.AboutArtistViewModel
import io.github.shizum4.hikarimusic.android.viewmodels.AlbumViewModel
import io.github.shizum4.hikarimusic.android.viewmodels.ArtistViewModel
import io.github.shizum4.hikarimusic.android.viewmodels.BrowseViewModel
import io.github.shizum4.hikarimusic.android.viewmodels.HistoryViewModel
import io.github.shizum4.hikarimusic.android.viewmodels.HomeViewModel
import io.github.shizum4.hikarimusic.android.viewmodels.LibraryViewModel
import io.github.shizum4.hikarimusic.android.viewmodels.PlaybackViewModel
import io.github.shizum4.hikarimusic.android.viewmodels.PlaylistViewModel
import io.github.shizum4.hikarimusic.android.viewmodels.SearchViewModel
import io.github.shizum4.hikarimusic.android.viewmodels.StatsViewModel
import io.github.shizum4.hikarimusic.shared.api.artwork.AnimatedArtworkService
import io.github.shizum4.hikarimusic.shared.api.artwork.DirectCanvasProvider
import io.github.shizum4.hikarimusic.shared.viewmodels.PlayerViewModel
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import org.koin.android.ext.koin.androidContext
import org.koin.core.module.dsl.singleOf
import org.koin.core.module.dsl.viewModel
import org.koin.core.module.dsl.viewModelOf
import org.koin.dsl.module

val viewModelsModule =
    module {
        singleOf(::PlayHistoryRepository)

        viewModel { StatsViewModel(get<PlayHistoryRepository>()) }

        viewModel { params ->
            AlbumViewModel(
                params.getOrNull(),
                get(),
                get(),
                get<CoroutineScope>(),
            )
        }

        singleOf(::AnimatedArtworkService)

        viewModel { params ->
            BrowseViewModel(params[0], params[1], params[2])
        }

        viewModel { params ->
            ArtistViewModel(params.getOrNull(), get(), get(), get<CoroutineScope>())
        }

        viewModel { (id: String, name: String) -> AboutArtistViewModel(id, name) }

        viewModel {
            PlaybackViewModel(
                androidContext().applicationContext as Application,
                get(),
                get(),
            )
        }

        viewModel { HistoryViewModel(get<PlayHistoryRepository>(), get<CoroutineScope>()) }
        viewModelOf(::LibraryViewModel)
        viewModel {
            HomeViewModel(
                database = get(),
                likedSongsName = androidContext().getString(R.string.liked_songs),
            )
        }
        viewModelOf(::SearchViewModel)
        single { DirectCanvasProvider(get()) }

        viewModel { params ->
            PlaylistViewModel(
                params.getOrNull(),
                get(),
                get<CoroutineScope>(),
                thumbnailHint = params[1],
            )
        }

        single {
            PlayerViewModel(
                playerConnection = get<PlayerConnection>(),
                imageLoader = get(),
                platformContext = androidContext().applicationContext,
                platform = AndroidPlayerPlatformServices(androidContext().applicationContext, get(), get()),
                lyricsRepository = get(),
                animatedArtworkService = get(),
                musicVideoResolver = get(),
                viewModelScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate),
            )
        }
    }
