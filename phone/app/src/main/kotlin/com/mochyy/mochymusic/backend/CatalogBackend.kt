package com.mochyy.mochymusic.backend

import com.mochyy.mochymusic.importer.SoundCloudLink
import kotlinx.coroutines.async
import kotlinx.coroutines.sync.withPermit
import com.mochyy.mochymusic.module.CatalogModule
import com.mochyy.mochymusic.module.CatalogSessionConfig
import com.mochyy.mochymusic.module.catalog.AccountInfo
import com.mochyy.mochymusic.module.catalog.AlbumItem
import com.mochyy.mochymusic.module.catalog.AlbumPage
import com.mochyy.mochymusic.module.catalog.ArtistItem
import com.mochyy.mochymusic.module.catalog.ArtistItemsContinuationPage
import com.mochyy.mochymusic.module.catalog.ArtistItemsPage
import com.mochyy.mochymusic.module.catalog.ArtistPage
import com.mochyy.mochymusic.module.catalog.BackendAudioStream
import com.mochyy.mochymusic.module.catalog.BackendVideoStreams
import com.mochyy.mochymusic.module.catalog.ReplayMarker
import com.mochyy.mochymusic.module.catalog.BrowseEndpoint
import com.mochyy.mochymusic.module.catalog.BrowseResult
import com.mochyy.mochymusic.module.catalog.CaptionCue
import com.mochyy.mochymusic.module.catalog.CaptionTrackInfo
import com.mochyy.mochymusic.module.catalog.CatalogItem
import com.mochyy.mochymusic.module.catalog.CatalogLocale
import com.mochyy.mochymusic.module.catalog.ChartsPage
import com.mochyy.mochymusic.module.catalog.ExplorePage
import com.mochyy.mochymusic.module.catalog.HistoryPage
import com.mochyy.mochymusic.module.catalog.HomePage
import com.mochyy.mochymusic.module.catalog.IpVersion
import com.mochyy.mochymusic.module.catalog.LibraryContinuationPage
import com.mochyy.mochymusic.module.catalog.LibraryPage
import com.mochyy.mochymusic.module.catalog.MediaInfo
import com.mochyy.mochymusic.module.catalog.MoodAndGenres
import com.mochyy.mochymusic.module.catalog.NextResult
import com.mochyy.mochymusic.module.catalog.PlaylistContinuationPage
import com.mochyy.mochymusic.module.catalog.PlaylistItem
import com.mochyy.mochymusic.module.catalog.PlaylistPage
import com.mochyy.mochymusic.module.catalog.RelatedPage
import com.mochyy.mochymusic.module.catalog.SearchFilter
import com.mochyy.mochymusic.module.catalog.SearchResult
import com.mochyy.mochymusic.module.catalog.SearchSuggestions
import com.mochyy.mochymusic.module.catalog.SearchSummaryPage
import com.mochyy.mochymusic.module.catalog.SongItem
import com.mochyy.mochymusic.module.catalog.StreamTrackingInfo
import com.mochyy.mochymusic.module.catalog.VideoCaptionsInfo
import com.mochyy.mochymusic.module.catalog.WatchEndpoint
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.io.IOException
import java.net.Proxy
import kotlin.random.Random

/** thrown when a caller asks for online catalog data while no catalog .mochypck is installed */
class NoBackendInstalledException(
    message: String = "This feature needs a compatible source pack.",
) : IOException(message)

/** thrown when the pack was asked and came back empty handed, so playback can tell that apart from a broken connection */
class NoPackAnswerException : IOException("No answer from source pack")

/** thrown when a caller asks for network media while offline mode is active */
class OfflineModeException(
    message: String = "Offline mode is enabled",
) : IOException(message)

/** single runtime gateway for catalog, search, browse, radio, audio/video streams, and sync */
object CatalogBackend {

    @Volatile
    private var activeModule: CatalogModule? = null

    @Volatile
    var accountWritesAllowed: Boolean = false
        set(value) {
            if (field == value) return
            field = value
            pushConfig()
        }

    private val _isAvailable = MutableStateFlow(false)
    val isAvailable: StateFlow<Boolean> = _isAvailable.asStateFlow()

    private val _activeProviderName = MutableStateFlow<String?>(null)
    val activeProviderName: StateFlow<String?> = _activeProviderName.asStateFlow()

    val activeModuleId: String?
        get() = activeModule?.info?.id

    @Volatile
    var locale: CatalogLocale = CatalogLocale("US", "en")
        set(value) {
            field = value
            pushConfig()
        }

    @Volatile
    var cookie: String? = null
        set(value) {
            field = value
            pushConfig()
        }

    @Volatile
    var visitorData: String? = null
        set(value) {
            field = value
            pushConfig()
        }

    @Volatile
    var dataSyncId: String? = null
        set(value) {
            field = value
            pushConfig()
        }

    @Volatile
    var authUser: String? = null
        set(value) {
            field = value
            pushConfig()
        }

    @Volatile
    var pageId: String? = null
        set(value) {
            field = value
            pushConfig()
        }

    @Volatile
    var useLoginForBrowse: Boolean = false
        set(value) {
            field = value
            pushConfig()
        }

    @Volatile
    var offline: Boolean = false
        set(value) {
            field = value
            pushConfig()
        }

    @Volatile
    var ipVersion: IpVersion = IpVersion.AUTO
        set(value) {
            field = value
            pushConfig()
        }

    @Volatile
    var proxy: Proxy? = null

    @Volatile
    var proxyAuth: String? = null

    @Volatile
    var streamEngine: String = "innertubex"
        set(value) {
            field = value
            pushConfig()
        }

    @Volatile
    var accountIsPremium: Boolean? = null
        set(value) {
            field = value
            pushConfig()
        }

    @Volatile
    var onPremiumDetected: ((Boolean) -> Unit)? = null

    val hasSessionToken: Boolean
        get() = activeModule?.hasSessionToken() == true

    /** called by ModuleRegistry whenever active modules or .mochypck packs change */
    fun setActive(module: CatalogModule?) {
        activeModule = module
        _isAvailable.value = module != null
        _activeProviderName.value = module?.info?.name
        if (module != null) {
            pushConfig()
            module.currentVisitorData()?.takeIf { it.isNotBlank() }?.let { visitorData = it }
        }
    }

    private fun pushConfig() {
        val config = CatalogSessionConfig(
            locale = locale,
            cookie = cookie,
            visitorData = visitorData,
            dataSyncId = dataSyncId,
            useLoginForBrowse = useLoginForBrowse && accountWritesAllowed,
            offline = offline,
            ipVersion = ipVersion,
            streamEngine = streamEngine,
            accountIsPremium = accountIsPremium,
            authUser = authUser,
            pageId = pageId,
        )
        BuiltInYouTubeCatalog.configureSession(config)
        activeModule?.let { module -> runCatching { module.configureSession(config) } }
    }

    private inline fun <T> withBackend(block: (CatalogModule) -> T): Result<T> {
        if (offline) return Result.failure(IOException("Offline mode is enabled"))
        val module = activeModule ?: return Result.failure(NoBackendInstalledException())
        return runCatching { block(module) }
    }

    private inline fun <T> withBackendNonNull(block: (CatalogModule) -> T?): Result<T> =
        withBackend(block).mapCatching { it ?: throw NoPackAnswerException() }

    fun clearGuestSession() {
        visitorData = null
        dataSyncId = null
        activeModule?.clearGuestSession()
    }

    suspend fun refreshVisitorData(): Result<String> = withBackendNonNull { it.refreshVisitorData() }.onSuccess { visitorData = it }

    suspend fun prewarm() {
        if (!offline) activeModule?.let { runCatching { it.prewarm() } }
    }

    fun trimMemory() {
        activeModule?.let { runCatching { it.trimMemory() } }
    }

    suspend fun releaseWebViews() {
        activeModule?.let { runCatching { it.releaseWebViews() } }
    }

    fun forceRefreshStream(itemId: String) {
        activeModule?.let { runCatching { it.forceRefreshStream(itemId) } }
    }

    fun newPlaybackNonce(): String {
        val alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
        return CharArray(16) { alphabet[Random.nextInt(alphabet.length)] }.concatToString()
    }

    private suspend fun <T> withPublicCatalog(block: suspend (CatalogModule) -> T): Result<T> {
        if (offline) return Result.failure(OfflineModeException())
        return try {
            val provider = activeModule ?: BuiltInYouTubeCatalog
            Result.success(block(provider))
        } catch (cancelled: kotlinx.coroutines.CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            Result.failure(error)
        }
    }

    val soundCloudFilter = SearchFilter("hikari:soundcloud")

    val spotifyFilter = SearchFilter("hikari:spotify")

    /** whether a Spotify account is signed in to search with */
    fun spotifySignedIn(): Boolean = com.mochyy.mochymusic.spotify.account.SpotifyAccounts.signedIn

    /** Spotify's catalogue for a search, each song swapped for its playable match so a tap plays it, in Spotify's order */
    suspend fun searchSpotify(query: String): List<SongItem> {
        if (offline) throw OfflineModeException()
        val session = com.mochyy.mochymusic.spotify.account.SpotifyAccounts.session()
            ?: throw java.io.IOException("Sign in to Spotify first")
        val found = com.mochyy.mochymusic.spotify.account.SpotifyCatalogClient(session).searchTracks(query).take(20)
        val matcher = com.mochyy.mochymusic.importer.TrackMatcher()
        val gate = kotlinx.coroutines.sync.Semaphore(4)
        return kotlinx.coroutines.coroutineScope {
            found.map { track ->
                async {
                    gate.withPermit {
                        matcher.match(
                            com.mochyy.mochymusic.importer.ImportedTrack(
                                title = track.title,
                                artist = track.artist,
                                album = track.album,
                                durationMs = track.durationMs.takeIf { it > 0 },
                                sourceId = track.uri,
                            ),
                        )
                    }
                }
            }.mapNotNull { it.await() }.distinctBy { it.id }
        }
    }

    suspend fun searchSoundCloud(query: String): Result<List<SongItem>> {
        if (offline) return Result.failure(OfflineModeException())
        return try {
            Result.success(SoundCloudLink.searchTracks(query))
        } catch (cancelled: kotlinx.coroutines.CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            Result.failure(error)
        }
    }

    /** soundcloud's songs, albums, playlists and artists for one search, each kind on its own so one failing leaves the rest */
    class SoundCloudResults(
        val tracks: List<SongItem> = emptyList(),
        val albums: List<AlbumItem> = emptyList(),
        val playlists: List<PlaylistItem> = emptyList(),
        val artists: List<ArtistItem> = emptyList(),
    ) {
        /** the artists and albums that match lead, then the songs, the playlists after */
        fun asItems(): List<CatalogItem> = artists.take(3) + albums.take(6) + tracks + playlists.take(6)
    }

    suspend fun searchSoundCloudAll(query: String): SoundCloudResults {
        if (offline) return SoundCloudResults()
        return kotlinx.coroutines.coroutineScope {
            suspend fun <T> safe(block: suspend () -> List<T>): List<T> = try {
                block()
            } catch (cancelled: kotlinx.coroutines.CancellationException) {
                throw cancelled
            } catch (error: Exception) {
                emptyList()
            }
            val tracks = async { safe { SoundCloudLink.searchTracks(query) } }
            val albums = async { safe { SoundCloudLink.searchAlbums(query) } }
            val playlists = async { safe { SoundCloudLink.searchPlaylists(query) } }
            val artists = async { safe { SoundCloudLink.searchArtists(query) } }
            SoundCloudResults(tracks.await(), albums.await(), playlists.await(), artists.await())
        }
    }

    suspend fun searchSuggestions(query: String): Result<SearchSuggestions> =
        withPublicCatalog { it.searchSuggestions(query) }

    suspend fun searchSummary(query: String): Result<SearchSummaryPage> =
        withPublicCatalog { it.searchSummary(query) }

    suspend fun search(query: String, filter: SearchFilter): Result<SearchResult> =
        if (filter == soundCloudFilter) runCatching { searchSoundCloudAll(query).asItems() }.map { SearchResult(it, null) }
        else if (filter == spotifyFilter) runCatching { searchSpotify(query) }.map { SearchResult(it, null) }
        else withPublicCatalog { it.search(query, filter) }

    suspend fun searchContinuation(continuation: String): Result<SearchResult> =
        withPublicCatalog { it.searchContinuation(continuation) }

    // ---- home, explore, charts, browse ----

    suspend fun home(continuation: String? = null, params: String? = null): Result<HomePage> =
        withBackend { it.home(continuation, params) }

    suspend fun explore(): Result<ExplorePage> =
        withBackend { it.explore() }

    suspend fun getChartsPage(continuation: String? = null): Result<ChartsPage> =
        withBackend { it.charts(continuation) }

    suspend fun moodAndGenres(): Result<List<MoodAndGenres>> =
        withBackend { it.moodAndGenres() }

    suspend fun newReleaseAlbums(): Result<List<AlbumItem>> =
        withBackend { it.newReleaseAlbums() }

    suspend fun browse(browseId: String, params: String? = null): Result<BrowseResult> =
        withBackend { it.browse(browseId, params) }

    // ---- entities ----

    suspend fun artist(browseId: String): Result<ArtistPage> =
        withPublicCatalog { it.artist(browseId) ?: throw NoPackAnswerException() }

    suspend fun artistItems(endpoint: BrowseEndpoint): Result<ArtistItemsPage> =
        withPublicCatalog { it.artistItems(endpoint) ?: throw NoPackAnswerException() }

    suspend fun artistItemsContinuation(continuation: String): Result<ArtistItemsContinuationPage> =
        withPublicCatalog { it.artistItemsContinuation(continuation) ?: throw NoPackAnswerException() }

    suspend fun album(browseId: String, withSongs: Boolean = true): Result<AlbumPage> =
        withPublicCatalog { it.album(browseId, withSongs) ?: throw NoPackAnswerException() }

    suspend fun albumSongs(playlistId: String): Result<List<SongItem>> =
        withPublicCatalog { it.albumSongs(playlistId) }

    suspend fun playlist(playlistId: String): Result<PlaylistPage> =
        withPublicCatalog { it.playlist(playlistId) ?: throw NoPackAnswerException() }

    suspend fun playlistContinuation(continuation: String): Result<PlaylistContinuationPage> =
        withPublicCatalog { it.playlistContinuation(continuation) ?: throw NoPackAnswerException() }

    suspend fun getMediaInfo(videoId: String): Result<MediaInfo> =
        withBackendNonNull { it.mediaInfo(videoId) }

    suspend fun getChannelId(browseId: String): String =
        withBackend { it.channelId(browseId).orEmpty() }.getOrDefault("")

    // ---- queues and radio ----

    suspend fun next(endpoint: WatchEndpoint, continuation: String? = null): Result<NextResult> =
        withPublicCatalog { it.next(endpoint, continuation) ?: throw NoPackAnswerException() }

    suspend fun related(endpoint: BrowseEndpoint): Result<RelatedPage> =
        withPublicCatalog { it.related(endpoint) ?: throw NoPackAnswerException() }

    suspend fun queue(videoIds: List<String>? = null, playlistId: String? = null): Result<List<SongItem>> =
        withPublicCatalog { it.queue(videoIds, playlistId) }

    // ---- audio and video stream resolution ----

    suspend fun resolveAudioStream(
        videoId: String,
        playlistId: String? = null,
        quality: String = "AUTO",
        networkMetered: Boolean = false,
        preferVideo: Boolean = false,
        preferStudio: Boolean = false,
        preferMp4: Boolean = false,
    ): Result<BackendAudioStream> = withPublicCatalog {
        it.resolveAudioStream(videoId, playlistId, quality, networkMetered, preferVideo, preferStudio, preferMp4)
            ?: throw NoPackAnswerException()
    }.onSuccess { stream ->
        if (stream.isPremium && accountIsPremium != true) {
            accountIsPremium = true
            onPremiumDetected?.invoke(true)
        }
    }

    suspend fun resolveVideoStreams(videoId: String): Result<BackendVideoStreams> =
        withBackendNonNull { it.resolveVideoStreams(videoId) }

    // ---- captions and transcripts ----

    suspend fun captions(videoId: String): Result<String> =
        withBackendNonNull { it.captions(videoId) }

    suspend fun videoCaptions(videoId: String): Result<VideoCaptionsInfo> =
        withBackendNonNull { it.videoCaptions(videoId) }

    suspend fun captionCues(captions: VideoCaptionsInfo, track: CaptionTrackInfo): Result<List<CaptionCue>> =
        withBackend { it.captionCues(captions, track) }

    suspend fun transcript(videoId: String): Result<String> =
        withBackendNonNull { it.transcript(videoId) }

    suspend fun mostReplayed(videoId: String): Result<List<ReplayMarker>> =
        withBackendNonNull { it.mostReplayed(videoId) }

    // ---- account and playlist sync ----

    suspend fun accountInfo(): Result<AccountInfo> =
        withPublicCatalog { it.accountInfo() ?: throw NoPackAnswerException() }

    suspend fun musicHistory(hlOverride: String? = null, maxRequests: Int = 1): Result<HistoryPage> =
        withPublicCatalog { it.musicHistory(hlOverride, maxRequests) ?: throw NoPackAnswerException() }

    suspend fun library(browseId: String, tabIndex: Int = 0): Result<LibraryPage> =
        withPublicCatalog { it.library(browseId, tabIndex) ?: throw NoPackAnswerException() }

    suspend fun libraryContinuation(continuation: String): Result<LibraryContinuationPage> =
        withPublicCatalog { it.libraryContinuation(continuation) ?: throw NoPackAnswerException() }

    private suspend fun <T> withAccountWrite(block: suspend (CatalogModule) -> T): Result<T> {
        if (!accountWritesAllowed || cookie.isNullOrBlank()) {
            return Result.failure(IOException("This profile keeps library changes in Hikari Music"))
        }
        return withPublicCatalog(block)
    }

    suspend fun likeVideo(videoId: String, like: Boolean): Result<Unit> =
        withAccountWrite { if (!it.likeVideo(videoId, like)) throw IOException("Like failed") }

    suspend fun likePlaylist(playlistId: String, like: Boolean): Result<Unit> =
        withAccountWrite { if (!it.likePlaylist(playlistId, like)) throw IOException("Like playlist failed") }

    suspend fun subscribeChannel(channelId: String, subscribe: Boolean): Result<Unit> =
        withAccountWrite { if (!it.subscribeChannel(channelId, subscribe)) throw IOException("Subscribe failed") }

    suspend fun toggleSongLibrary(songId: String, addToLibrary: Boolean): Result<Unit> =
        withAccountWrite { if (!it.toggleSongLibrary(songId, addToLibrary)) throw IOException("Library toggle failed") }

    suspend fun feedback(tokens: List<String>): Result<Unit> =
        withAccountWrite { if (!it.feedback(tokens)) throw IOException("Feedback failed") }

    suspend fun createPlaylist(title: String): String =
        withAccountWrite { it.createPlaylist(title) ?: throw NoPackAnswerException() }.getOrThrow()

    suspend fun renamePlaylist(playlistId: String, name: String): Result<Unit> =
        withAccountWrite { if (!it.renamePlaylist(playlistId, name)) throw IOException("Rename failed") }

    suspend fun deletePlaylist(playlistId: String): Result<Unit> =
        withAccountWrite { if (!it.deletePlaylist(playlistId)) throw IOException("Delete failed") }

    suspend fun addToPlaylist(playlistId: String, videoId: String): Result<Unit> =
        withAccountWrite { if (!it.addToPlaylist(playlistId, videoId)) throw IOException("Add to playlist failed") }

    suspend fun addVideosToPlaylist(playlistId: String, videoIds: List<String>): Result<Unit> =
        withAccountWrite { if (!it.addVideosToPlaylist(playlistId, videoIds)) throw IOException("Add videos failed") }

    suspend fun addVideosToPlaylistWithSetVideoIds(playlistId: String, videoIds: List<String>): Result<List<Pair<String, String>>> =
        withAccountWrite { it.addVideosToPlaylistWithSetVideoIds(playlistId, videoIds) }

    suspend fun addPlaylistToPlaylist(playlistId: String, addPlaylistId: String): Result<Unit> =
        withAccountWrite { if (!it.addPlaylistToPlaylist(playlistId, addPlaylistId)) throw IOException("Add playlist failed") }

    suspend fun removeFromPlaylist(playlistId: String, videoId: String, setVideoId: String): Result<Unit> =
        withAccountWrite { if (!it.removeFromPlaylist(playlistId, videoId, setVideoId)) throw IOException("Remove from playlist failed") }

    suspend fun moveSongPlaylist(playlistId: String, setVideoId: String, successorSetVideoId: String?): Result<Unit> =
        withAccountWrite { if (!it.moveSongPlaylist(playlistId, setVideoId, successorSetVideoId)) throw IOException("Move song failed") }

    suspend fun playbackTracking(videoId: String, playlistId: String? = null): Result<StreamTrackingInfo> =
        withPublicCatalog { it.playbackTracking(videoId, playlistId) ?: throw NoPackAnswerException() }

    suspend fun registerPlayback(tracking: StreamTrackingInfo, cpn: String): Result<Unit> =
        withAccountWrite { if (!it.registerPlayback(tracking, cpn)) throw IOException("Playback registration failed") }

    suspend fun reportAtr(tracking: StreamTrackingInfo, cpn: String): Result<Unit> =
        withAccountWrite { if (!it.reportAtr(tracking, cpn)) throw IOException("ATR report failed") }

    suspend fun reportWatchtime(
        tracking: StreamTrackingInfo,
        cpn: String,
        playedSeconds: Double,
        totalSeconds: Double,
        startSeconds: Double = 0.0,
        isFinal: Boolean = false,
    ): Result<Unit> =
        withAccountWrite {
            if (!it.reportWatchtime(tracking, cpn, playedSeconds, totalSeconds, startSeconds, isFinal)) {
                throw IOException("Watchtime report failed")
            }
        }
}

private const val MAX_CONTINUATION_PAGES = 500
private const val MAX_CONSECUTIVE_EMPTY_PAGES = 3

private suspend fun <T> fetchContinuationWithRetry(block: suspend () -> Result<T>): T? {
    var waitMs = 600L
    repeat(3) { attempt ->
        val res = block()
        if (res.isSuccess) return res.getOrNull()
        if (attempt < 2) {
            delay(waitMs)
            waitMs *= 2
        }
    }
    return null
}

/** walks continuation pages of a playlist until exhausted or the safety cap is reached */
@JvmName("completedPlaylistPage")
suspend fun Result<PlaylistPage>.completed(): Result<PlaylistPage> = runCatching {
    val page = getOrThrow()
    val songs = page.songs.toMutableList()
    var continuation = page.songsContinuation
    val seen = HashSet<String>()
    var requests = 0
    var emptyStreak = 0
    while (continuation != null && requests < MAX_CONTINUATION_PAGES && seen.add(continuation)) {
        val token = continuation
        requests++
        val next = fetchContinuationWithRetry { CatalogBackend.playlistContinuation(token) } ?: break
        if (next.songs.isEmpty()) {
            emptyStreak++
            if (emptyStreak >= MAX_CONSECUTIVE_EMPTY_PAGES) break
        } else {
            emptyStreak = 0
            songs += next.songs
        }
        continuation = next.continuation
    }
    page.copy(songs = songs, songsContinuation = continuation)
}

/** walks continuation pages of a library shelf until exhausted or the safety cap is reached */
@JvmName("completedLibraryPage")
suspend fun Result<LibraryPage>.completed(): Result<LibraryPage> = runCatching {
    val page = getOrThrow()
    val items = page.items.toMutableList()
    var continuation = page.continuation
    val seen = HashSet<String>()
    var requests = 0
    var emptyStreak = 0
    while (continuation != null && requests < MAX_CONTINUATION_PAGES && seen.add(continuation)) {
        val token = continuation
        requests++
        val next = fetchContinuationWithRetry { CatalogBackend.libraryContinuation(token) } ?: break
        if (next.items.isEmpty()) {
            emptyStreak++
            if (emptyStreak >= MAX_CONSECUTIVE_EMPTY_PAGES) break
        } else {
            emptyStreak = 0
            items += next.items
        }
        continuation = next.continuation
    }
    page.copy(items = items, continuation = continuation)
}
