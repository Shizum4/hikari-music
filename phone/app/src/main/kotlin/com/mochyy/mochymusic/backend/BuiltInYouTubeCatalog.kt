package com.mochyy.mochymusic.backend

import com.mochyy.mochymusic.module.CatalogModule
import com.mochyy.mochymusic.module.CatalogSessionConfig
import io.ktor.client.statement.HttpResponse
import io.ktor.http.isSuccess
import com.mochyy.mochymusic.module.ModuleInfo
import com.mochyy.mochymusic.module.catalog.*
import com.music.innertube.YouTube
import com.music.innertube.models.BrowseEndpoint as YouTubeBrowseEndpoint
import com.music.innertube.models.YTItem
import com.music.innertube.models.YouTubeLocale
import com.music.innertube.models.Artist as YouTubeArtist
import com.music.innertube.models.WatchEndpoint as YouTubeEndpoint
import com.music.innertube.models.SongItem as YouTubeSong
import com.music.innertube.models.AlbumItem as YouTubeAlbum
import com.music.innertube.models.ArtistItem as YouTubeArtistPage
import com.music.innertube.models.PlaylistItem as YouTubePlaylist

internal object BuiltInYouTubeCatalog : CatalogModule {
    override val info = ModuleInfo("youtube", "YouTube Music", "1", "Built-in YouTube Music catalog")

    override fun attach(host: com.mochyy.mochymusic.module.ModuleHost) = Unit

    override fun configureSession(config: CatalogSessionConfig) {
        val locale = YouTubeLocale(config.locale.gl, config.locale.hl)
        if (YouTube.locale != locale) YouTube.locale = locale
        if (YouTube.visitorData != config.visitorData) YouTube.visitorData = config.visitorData
        if (YouTube.dataSyncId != config.dataSyncId) YouTube.dataSyncId = config.dataSyncId
        if (YouTube.cookie != config.cookie) YouTube.cookie = config.cookie
        YouTube.useLoginForBrowse = config.useLoginForBrowse && CatalogBackend.accountWritesAllowed
        YouTube.offline = config.offline
    }

    override suspend fun accountInfo(): AccountInfo = YouTube.accountInfo().getOrThrow().let {
        AccountInfo(it.name, it.email, it.channelHandle, it.thumbnailUrl, it.isPremium)
    }

    override suspend fun library(browseId: String, tabIndex: Int): LibraryPage =
        YouTube.library(browseId, tabIndex).getOrThrow().let { page ->
            LibraryPage(page.items.map { it.toCatalogItem() }, page.continuation)
        }

    override suspend fun musicHistory(hlOverride: String?, maxRequests: Int): HistoryPage =
        YouTube.musicHistory(hlOverride, maxRequests).getOrThrow().let { history ->
            HistoryPage(history.sections?.map { HistoryPage.HistorySection(it.title, it.songs.map { song -> song.toSong() }) })
        }

    override suspend fun libraryContinuation(continuation: String): LibraryContinuationPage =
        YouTube.libraryContinuation(continuation).getOrThrow().let { page ->
            LibraryContinuationPage(page.items.map { it.toCatalogItem() }, page.continuation)
        }

    private fun Result<HttpResponse>.succeeded() = getOrThrow().status.isSuccess()

    override suspend fun likeVideo(videoId: String, like: Boolean): Boolean =
        YouTube.likeVideo(videoId, like).succeeded()

    override suspend fun likePlaylist(playlistId: String, like: Boolean): Boolean =
        YouTube.likePlaylist(playlistId, like).succeeded()

    override suspend fun subscribeChannel(channelId: String, subscribe: Boolean): Boolean =
        YouTube.subscribeChannel(channelId, subscribe).succeeded()

    override suspend fun toggleSongLibrary(videoId: String, addToLibrary: Boolean): Boolean =
        YouTube.toggleSongLibrary(videoId, addToLibrary).getOrThrow()

    override suspend fun feedback(tokens: List<String>): Boolean = YouTube.feedback(tokens).getOrThrow()

    override suspend fun createPlaylist(title: String): String = YouTube.createPlaylist(title)

    override suspend fun renamePlaylist(playlistId: String, name: String): Boolean =
        YouTube.renamePlaylist(playlistId, name).succeeded()

    override suspend fun deletePlaylist(playlistId: String): Boolean = YouTube.deletePlaylist(playlistId).succeeded()

    override suspend fun addToPlaylist(playlistId: String, videoId: String): Boolean =
        YouTube.addToPlaylist(playlistId, videoId).succeeded()

    override suspend fun addVideosToPlaylist(playlistId: String, videoIds: List<String>): Boolean {
        YouTube.addVideosToPlaylist(playlistId, videoIds).getOrThrow()
        return true
    }

    override suspend fun addVideosToPlaylistWithSetVideoIds(playlistId: String, videoIds: List<String>): List<Pair<String, String>> =
        YouTube.addVideosToPlaylistWithSetVideoIds(playlistId, videoIds).getOrThrow()

    override suspend fun addPlaylistToPlaylist(playlistId: String, addPlaylistId: String): Boolean =
        YouTube.addPlaylistToPlaylist(playlistId, addPlaylistId).succeeded()

    override suspend fun removeFromPlaylist(playlistId: String, videoId: String, setVideoId: String): Boolean =
        YouTube.removeFromPlaylist(playlistId, videoId, setVideoId).succeeded()

    override suspend fun moveSongPlaylist(playlistId: String, setVideoId: String, successorSetVideoId: String?): Boolean =
        YouTube.moveSongPlaylist(playlistId, setVideoId, successorSetVideoId).succeeded()

    override suspend fun searchSuggestions(query: String): SearchSuggestions {
        val page = YouTube.searchSuggestions(query).getOrThrow()
        return SearchSuggestions(page.queries, page.recommendedItems.map { it.toCatalogItem() })
    }

    override suspend fun searchSummary(query: String): SearchSummaryPage {
        val page = YouTube.searchSummary(query).getOrThrow()
        return SearchSummaryPage(page.summaries.map { section ->
            SearchSummary(section.title, section.items.map { it.toCatalogItem() })
        })
    }

    override suspend fun search(query: String, filter: SearchFilter): SearchResult =
        YouTube.search(query, YouTube.SearchFilter(filter.value)).getOrThrow().toCatalogPage()

    override suspend fun searchContinuation(continuation: String): SearchResult =
        YouTube.searchContinuation(continuation).getOrThrow().toCatalogPage()

    override suspend fun album(browseId: String, withSongs: Boolean): AlbumPage {
        val page = YouTube.album(browseId, withSongs).getOrThrow()
        return AlbumPage(
            page.album.toAlbum(), page.songs.map { it.toSong() },
            page.otherVersions.map { it.toAlbum() }, page.releasesForYou.map { it.toAlbum() },
            page.description, page.descriptionRuns?.map { TextRun(it.text) },
        )
    }

    override suspend fun albumSongs(playlistId: String): List<SongItem> =
        YouTube.albumSongs(playlistId).getOrThrow().map { it.toSong() }

    override suspend fun playlist(playlistId: String): PlaylistPage {
        val page = YouTube.playlist(playlistId).getOrThrow()
        return PlaylistPage(
            page.playlist.toPlaylist(), page.songs.map { it.toSong() },
            page.songsContinuation, page.continuation, page.related?.map { it.toCatalogItem() },
        )
    }

    override suspend fun playlistContinuation(continuation: String): PlaylistContinuationPage {
        val page = YouTube.playlistContinuation(continuation).getOrThrow()
        return PlaylistContinuationPage(page.songs.map { it.toSong() }, page.continuation)
    }

    override suspend fun artist(browseId: String): ArtistPage {
        val page = YouTube.artist(browseId).getOrThrow()
        return ArtistPage(
            page.artist.toArtist(),
            page.sections.map { section ->
                ArtistSection(section.title, section.items.map { it.toCatalogItem() }, section.moreEndpoint?.toBrowse())
            },
            page.description, page.subscriberCountText, page.monthlyListenerCount,
            page.descriptionRuns?.map { TextRun(it.text) }, page.subscribed,
        )
    }

    override suspend fun artistItems(endpoint: BrowseEndpoint): ArtistItemsPage {
        val page = YouTube.artistItems(YouTubeBrowseEndpoint(endpoint.browseId, endpoint.params)).getOrThrow()
        return ArtistItemsPage(page.title, page.items.map { it.toCatalogItem() }, page.continuation)
    }

    override suspend fun artistItemsContinuation(continuation: String): ArtistItemsContinuationPage {
        val page = YouTube.artistItemsContinuation(continuation).getOrThrow()
        return ArtistItemsContinuationPage(page.items.map { it.toCatalogItem() }, page.continuation)
    }

    override suspend fun queue(videoIds: List<String>?, playlistId: String?): List<SongItem> =
        YouTube.queue(videoIds, playlistId).getOrThrow().map { it.toSong() }

    override suspend fun next(endpoint: WatchEndpoint, continuation: String?): NextResult {
        val page = YouTube.next(
            YouTubeEndpoint(endpoint.videoId, endpoint.playlistId, endpoint.playlistSetVideoId, endpoint.params, endpoint.index),
            continuation,
        ).getOrThrow()
        return NextResult(
            page.title, page.items.map { it.toSong() }, page.currentIndex,
            page.lyricsEndpoint?.toBrowse(), page.relatedEndpoint?.toBrowse(), page.continuation, page.endpoint.toEndpoint(),
        )
    }

    override suspend fun related(endpoint: BrowseEndpoint): RelatedPage =
        YouTube.related(YouTubeBrowseEndpoint(endpoint.browseId, endpoint.params)).getOrThrow().let { page ->
            RelatedPage(page.songs.map { it.toSong() }, page.albums.map { it.toAlbum() },
                page.artists.map { it.toArtist() }, page.playlists.map { it.toPlaylist() })
        }

    override suspend fun resolveAudioStream(
        videoId: String,
        playlistId: String?,
        quality: String,
        networkMetered: Boolean,
        preferVideo: Boolean,
        preferStudio: Boolean,
        preferMp4: Boolean,
    ): BackendAudioStream = BuiltInYouTubeAudio.resolve(videoId, CatalogBackend.locale, quality, networkMetered, preferMp4)

    private fun YouTubeBrowseEndpoint.toBrowse() = BrowseEndpoint(
        browseId, params, browseEndpointContextSupportedConfigs?.browseEndpointContextMusicConfig?.pageType,
    )

    private fun com.music.innertube.pages.SearchResult.toCatalogPage() =
        SearchResult(items.map { it.toCatalogItem() }, continuation)

    private fun YouTubeArtist.toRef() = CatalogArtistRef(name, id)

    private fun YouTubeEndpoint.toEndpoint() = WatchEndpoint(
        videoId, playlistId, playlistSetVideoId, params, index,
        watchEndpointMusicSupportedConfigs?.watchEndpointMusicConfig?.musicVideoType,
    )

    private fun YTItem.toCatalogItem(): CatalogItem = when (this) {
        is YouTubeSong -> toSong()
        is YouTubeAlbum -> toAlbum()
        is YouTubePlaylist -> toPlaylist()
        is YouTubeArtistPage -> toArtist()
    }

    private fun YouTubeSong.toSong() = SongItem(
        id = id, title = title, artists = artists.map { it.toRef() },
        album = album?.let { CatalogAlbumRef(it.name, it.id) }, duration = duration,
        musicVideoType = musicVideoType, chartPosition = chartPosition, chartChange = chartChange,
        thumbnail = thumbnail, explicit = explicit, endpoint = endpoint?.toEndpoint(),
        setVideoId = setVideoId, libraryAddToken = libraryAddToken, libraryRemoveToken = libraryRemoveToken,
        historyRemoveToken = historyRemoveToken, externalShareUrl = shareLink,
    )

    private fun YouTubeAlbum.toAlbum() = AlbumItem(
        browseId, playlistId, id, title, artists?.map { it.toRef() }, year, thumbnail, explicit, description, shareLink,
    )

    private fun YouTubePlaylist.toPlaylist() = PlaylistItem(
        id, title, author?.toRef(), songCountText, thumbnail, playEndpoint?.toEndpoint(),
        shuffleEndpoint?.toEndpoint(), radioEndpoint?.toEndpoint(), isEditable, shareLink,
    )

    private fun YouTubeArtistPage.toArtist() = ArtistItem(
        id, title, thumbnail, channelId, playEndpoint?.toEndpoint(), shuffleEndpoint?.toEndpoint(),
        radioEndpoint?.toEndpoint(), shareLink,
    )
}
