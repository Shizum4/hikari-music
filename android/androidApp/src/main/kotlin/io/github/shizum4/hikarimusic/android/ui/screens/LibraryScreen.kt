@file:OptIn(ExperimentalMaterial3ExpressiveApi::class)

package io.github.shizum4.hikarimusic.android.ui.screens

import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Handler
import android.os.Looper
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenuGroup
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MenuDefaults
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.shizum4.hikarimusic.android.LocalMiniPlayerBottomInset
import io.github.shizum4.hikarimusic.android.extensions.isInternetConnected
import io.github.shizum4.hikarimusic.android.listentogether.AndroidListenTogetherManager
import io.github.shizum4.hikarimusic.android.playback.LocalPlayerConnection
import io.github.shizum4.hikarimusic.android.spotify.SpotifyPlayback
import io.github.shizum4.hikarimusic.android.ui.component.AdaptiveModalBottomSheet
import io.github.shizum4.hikarimusic.android.ui.component.SwipeGestureHandler
import io.github.shizum4.hikarimusic.android.ui.component.tabContentTopPadding
import io.github.shizum4.hikarimusic.android.ui.components.handleItemClick
import io.github.shizum4.hikarimusic.android.ui.menu.AlbumMenu
import io.github.shizum4.hikarimusic.android.ui.menu.ArtistMenu
import io.github.shizum4.hikarimusic.android.ui.menu.CollectionExportDialog
import io.github.shizum4.hikarimusic.android.ui.menu.PlaylistMenu
import io.github.shizum4.hikarimusic.android.ui.menu.PodcastMenu
import io.github.shizum4.hikarimusic.android.ui.menu.SongMenu
import io.github.shizum4.hikarimusic.android.ui.utils.playSong
import io.github.shizum4.hikarimusic.android.utils.startActivitySafely
import io.github.shizum4.hikarimusic.android.viewmodels.LibraryViewModel
import io.github.shizum4.hikarimusic.android.viewmodels.loadOrderedCachedSongs
import io.github.shizum4.hikarimusic.shared.api.playlistSongs
import io.github.shizum4.hikarimusic.shared.db.MusicDatabase
import io.github.shizum4.hikarimusic.shared.db.entities.toPlaylistItem
import io.github.shizum4.hikarimusic.shared.db.entities.toSongItem
import io.github.shizum4.hikarimusic.shared.db.isHistoryPlaylistId
import io.github.shizum4.hikarimusic.shared.db.refreshUploadedSongs
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.action_cannot_be_undone
import io.github.shizum4.hikarimusic.shared.generated.resources.android_auto_youtube_playlist
import io.github.shizum4.hikarimusic.shared.generated.resources.cancel
import io.github.shizum4.hikarimusic.shared.generated.resources.create_playlist
import io.github.shizum4.hikarimusic.shared.generated.resources.delete
import io.github.shizum4.hikarimusic.shared.generated.resources.delete_playlist_question
import io.github.shizum4.hikarimusic.shared.generated.resources.error_occurred
import io.github.shizum4.hikarimusic.shared.generated.resources.hide_from_library
import io.github.shizum4.hikarimusic.shared.generated.resources.import_playlist
import io.github.shizum4.hikarimusic.shared.generated.resources.local_playlist
import io.github.shizum4.hikarimusic.shared.generated.resources.more_options
import io.github.shizum4.hikarimusic.shared.generated.resources.new_playlist
import io.github.shizum4.hikarimusic.shared.generated.resources.playlist_name
import io.github.shizum4.hikarimusic.shared.generated.resources.remove_from_library
import io.github.shizum4.hikarimusic.shared.generated.resources.rename
import io.github.shizum4.hikarimusic.shared.generated.resources.rename_playlist
import io.github.shizum4.hikarimusic.shared.generated.resources.share_album
import io.github.shizum4.hikarimusic.shared.generated.resources.share_artist
import io.github.shizum4.hikarimusic.shared.generated.resources.share_playlist
import io.github.shizum4.hikarimusic.shared.generated.resources.share_podcast
import io.github.shizum4.hikarimusic.shared.generated.resources.share_song
import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_library
import io.github.shizum4.hikarimusic.shared.model.AlbumItem
import io.github.shizum4.hikarimusic.shared.model.ArtistTiny
import io.github.shizum4.hikarimusic.shared.model.ArtistItem
import io.github.shizum4.hikarimusic.shared.model.PlaylistItem
import io.github.shizum4.hikarimusic.shared.model.PodcastItem
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.model.YTItem
import io.github.shizum4.hikarimusic.shared.settings.BlockedContent
import io.github.shizum4.hikarimusic.shared.settings.HiddenLibraryItem
import io.github.shizum4.hikarimusic.shared.settings.HiddenLibraryItems
import io.github.shizum4.hikarimusic.shared.settings.LibraryFilterType
import io.github.shizum4.hikarimusic.shared.settings.Settings
import io.github.shizum4.hikarimusic.shared.settings.initialLibraryFilter
import io.github.shizum4.hikarimusic.shared.state.GlobalYouTubeRepository
import io.github.shizum4.hikarimusic.shared.state.SongLikeState
import io.github.shizum4.hikarimusic.shared.ui.LocalIsTv
import io.github.shizum4.hikarimusic.shared.ui.components.AlertDialog
import io.github.shizum4.hikarimusic.shared.ui.components.ChipShelf
import io.github.shizum4.hikarimusic.shared.ui.components.FabMenuPopup
import io.github.shizum4.hikarimusic.shared.ui.components.LibraryItemContainer
import io.github.shizum4.hikarimusic.shared.ui.components.PlaylistDeleteConfirmation
import io.github.shizum4.hikarimusic.shared.ui.components.PopupVisibility
import io.github.shizum4.hikarimusic.shared.ui.components.RefreshIndicator
import io.github.shizum4.hikarimusic.shared.ui.components.ScrollingAddButton
import io.github.shizum4.hikarimusic.shared.ui.components.rememberScrollingFabState
import io.github.shizum4.hikarimusic.shared.ui.icons.HikariIcons
import io.github.shizum4.hikarimusic.shared.ui.menu.groupedMenuItemShapes
import io.github.shizum4.hikarimusic.shared.ui.menu.loadMediaItemSongs
import io.github.shizum4.hikarimusic.shared.ui.navigation.LocalRootContentActive
import io.github.shizum4.hikarimusic.shared.ui.navigation.navigationPopupSource
import io.github.shizum4.hikarimusic.shared.ui.screens.LibraryAutoPlaylist
import io.github.shizum4.hikarimusic.shared.ui.screens.libraryAutoPlaylists
import io.github.shizum4.hikarimusic.shared.ui.screens.LibraryContent
import io.github.shizum4.hikarimusic.shared.ui.screens.LibraryFilter
import io.github.shizum4.hikarimusic.shared.ui.screens.libraryContentText
import io.github.shizum4.hikarimusic.shared.ui.screens.rememberLibrarySearchScrollState
import io.github.shizum4.hikarimusic.shared.ui.theme.gridCellShape
import io.github.shizum4.hikarimusic.shared.ui.tv.tvFocusHighlight
import io.github.shizum4.hikarimusic.android.ui.utils.resolveMediaLink
import io.github.shizum4.hikarimusic.shared.utils.ShareUrls
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.datetime.TimeZone
import kotlinx.datetime.toInstant
import org.jetbrains.compose.resources.stringResource
import org.koin.androidx.compose.koinViewModel
import org.koin.compose.koinInject

@OptIn(
    ExperimentalMaterial3Api::class,
    ExperimentalMaterial3ExpressiveApi::class,
)
@Composable
fun LibraryScreen(
    onNavigateToAlbum: (String) -> Unit = {},
    onNavigateToPlaylist: (String, String?) -> Unit = { _, _ -> },
    onNavigateToArtist: (String) -> Unit = {},
    onNavigateToPodcast: (String) -> Unit = {},
    onNavigateToAutoPlaylist: ((String) -> Unit)? = null,
    onNavigateToPlaylistImport: () -> Unit = {},
    onNavigateToSpotifyLibrary: () -> Unit = {},
    floatingActionsBottomInset: State<Dp>,
    scrollToTopEvents: Flow<Long> = emptyFlow(),
    viewModel: LibraryViewModel = koinViewModel(),
) {
    val spotify: SpotifyPlayback = koinInject()
    val fullSpotifyAccount by spotify.fullAccountEnabled.collectAsStateWithLifecycle()
    val shareAlbumText = stringResource(Res.string.share_album)
    val shareArtistText = stringResource(Res.string.share_artist)
    val sharePlaylistText = stringResource(Res.string.share_playlist)
    val sharePodcastText = stringResource(Res.string.share_podcast)
    val shareSongText = stringResource(Res.string.share_song)
    val errorOccurredText = stringResource(Res.string.error_occurred)

    val playerConnection = LocalPlayerConnection.current
    val isGuestPlaybackLocked by AndroidListenTogetherManager.isGuestPlaybackLockedFlow.collectAsStateWithLifecycle()
    val currentSong by playerConnection?.currentSong?.collectAsStateWithLifecycle() ?: remember { mutableStateOf(null) }
    val isPlaying by playerConnection?.isPlaying?.collectAsStateWithLifecycle() ?: remember { mutableStateOf(false) }
    val rootActive = LocalRootContentActive.current
    val currentRootActive by rememberUpdatedState(rootActive)
    val navigationScope = key(rootActive) { rememberCoroutineScope() }
    val context = LocalContext.current
    val database: MusicDatabase = koinInject()
    val scope = rememberCoroutineScope()
    var searchQuery by remember { mutableStateOf("") }
    val libraryGridState = rememberLazyGridState()
    val activeLibraryGridState = rememberLibrarySearchScrollState(searchQuery, libraryGridState)
    val currentLibraryGridState by rememberUpdatedState(activeLibraryGridState)
    val uiState by viewModel.uiState.collectAsStateWithLifecycle()
    val profileId = Settings.shared.currentProfileId
    val diskSongs by key(profileId) {
        // virtual library: likes list without a file and stream when played
        remember(database, profileId) { database.dao().hikariLibrarySongs(profileId) }
            .collectAsStateWithLifecycle(initialValue = emptyList())
    }
    val diskPlaylists by key(profileId) {
        remember(database, profileId) { database.dao().hikariLibraryPlaylists(profileId) }
            .collectAsStateWithLifecycle(initialValue = emptyList())
    }
    val savedAlbums by remember(database, profileId) { database.dao().hikariSavedAlbums() }
        .collectAsStateWithLifecycle(initialValue = emptyList())
    val likedSongs by SongLikeState.likedSongsFlow.collectAsStateWithLifecycle()
    val diskItems = remember(diskSongs, diskPlaylists, savedAlbums, likedSongs) {
        val saved = savedAlbums.map { row ->
            AlbumItem(
                row.album.id,
                row.album.title,
                row.album.thumbnailUrl,
                row.artists.map { ArtistTiny(if (it.isLocal) null else it.id, it.name, it.thumbnailUrl) },
                libraryAddedAt = row.album.bookmarkedAt?.toInstant(TimeZone.UTC)?.toEpochMilliseconds(),
            )
        }
        val stored = diskSongs.map { row ->
            val added = row.song.likedDate ?: row.song.inLibrary
            row.toSongItem().let { song ->
                song.copy(libraryAddedAt = song.downloadedAt ?: added?.toInstant(TimeZone.UTC)?.toEpochMilliseconds())
            }
        }
        // likes live in SongLikeState, not in the song table: list them too, the stored row (with
        // its file) wins, and the likes list is newest first, which gives undated likes their order
        val byId = stored.associateBy { it.id }
        val newest = System.currentTimeMillis()
        val liked = likedSongs.mapIndexed { at, song ->
            byId[song.id] ?: song.copy(libraryAddedAt = song.libraryAddedAt ?: (newest - at))
        }
        val songs = (liked + stored).distinctBy { it.id }
        val albums = songs.mapNotNull { song ->
            val album = song.album ?: return@mapNotNull null
            val id = album.id ?: return@mapNotNull null
            AlbumItem(id, album.name, song.thumbnail, song.artists, isDownloaded = song.downloadedAt != null, libraryAddedAt = song.libraryAddedAt)
        }
        val allAlbums = (saved + albums).distinctBy { it.id }
        val artists = songs.flatMap { song ->
            song.artists.mapNotNull { artist -> artist.id?.let { ArtistItem(it, artist.name, artist.thumbnail ?: song.thumbnail) } }
        }.distinctBy { it.id }
        val playlists = diskPlaylists.map { preview ->
            val item = preview.playlist.toPlaylistItem(preview.songCount)
            item.copy(thumbnail = item.thumbnail?.takeIf(String::isNotBlank) ?: preview.previewThumbnail)
        }
        songs + allAlbums + artists + playlists
    }
    val diskIds = remember(diskItems) { diskItems.filterIsInstance<SongItem>().mapTo(hashSetOf()) { it.id } }
    val contentMatchedSongs by viewModel.contentMatchedSongs.collectAsStateWithLifecycle()
    val contentSearchHasMore by viewModel.contentSearchHasMore.collectAsStateWithLifecycle()
    val contentFilterVersion by BlockedContent.version.collectAsStateWithLifecycle()

    var lastScrollToTopEvent by rememberSaveable { mutableLongStateOf(-1L) }
    LaunchedEffect(scrollToTopEvents) {
        scrollToTopEvents.collect { event ->
            if (event != lastScrollToTopEvent) {
                lastScrollToTopEvent = event
                currentLibraryGridState.scrollToItem(0)
            }
        }
    }
    var showNewPlaylistMenu by remember { mutableStateOf(false) }
    var selectedFilter by
        remember {
            mutableStateOf(
                when (Settings.shared.initialLibraryFilter()) {
                    LibraryFilterType.DEFAULT, LibraryFilterType.ALL -> {
                        null
                    }

                    LibraryFilterType.TRACKS -> {
                        LibraryFilter.TRACKS
                    }

                    LibraryFilterType.PLAYLISTS -> {
                        LibraryFilter.PLAYLISTS
                    }

                    LibraryFilterType.ARTISTS -> {
                        LibraryFilter.ARTISTS
                    }

                    LibraryFilterType.ALBUMS -> {
                        LibraryFilter.ALBUMS
                    }

                    // podcasts have no chip in Hikari Music: a stored Podcasts filter opens the whole Library
                    LibraryFilterType.PODCASTS -> {
                        null
                    }
                },
            )
        }

    BackHandler(enabled = rootActive && selectedFilter != null) {
        selectedFilter = null
        Settings.shared.libraryFilter = LibraryFilterType.ALL
    }
    val gridFilter = selectedFilter?.let { LibraryFilterType.valueOf(it.name) } ?: LibraryFilterType.ALL
    val isGridView = Settings.shared.libraryGridView(gridFilter)
    var manualOrder by remember { mutableStateOf(Settings.shared.libraryManualOrder) }
    var isSearchOpen by remember { mutableStateOf(false) }
    val hiddenItemVersion by HiddenLibraryItems.version.collectAsStateWithLifecycle()
    var menuItem by remember { mutableStateOf<Pair<HiddenLibraryItem, YTItem?>?>(null) }
    var showCreateDialog by remember { mutableStateOf(false) }
    var createName by remember { mutableStateOf("") }
    var remoteCreationAvailable by remember { mutableStateOf(false) }
    var createLocally by remember { mutableStateOf(true) }
    var playlistToRename by remember { mutableStateOf<PlaylistItem?>(null) }
    var renameName by remember { mutableStateOf("") }
    val deleteConfirmation = remember { PlaylistDeleteConfirmation(scope) }
    var exportItem by remember { mutableStateOf<YTItem?>(null) }
    var autoPlaylistToExport by remember { mutableStateOf<LibraryAutoPlaylist?>(null) }
    var networkAvailable by remember { mutableStateOf(context.isInternetConnected()) }
    var observedOffline by remember { mutableStateOf(!networkAvailable) }
    val hiddenItemKeys = remember(hiddenItemVersion, contentFilterVersion) { HiddenLibraryItems.keys() }
    val isLandscape = LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE
    val miniPlayerInset = LocalMiniPlayerBottomInset.current
    val topPadding = tabContentTopPadding()
    val moreOptionsLabel = stringResource(Res.string.more_options)
    val autoPlaylists = libraryAutoPlaylists().filter { it.type == "liked" }

    fun share(
        url: String,
        chooserTitle: String,
    ) {
        val intent =
            Intent(Intent.ACTION_SEND).apply {
                type = "text/plain"
                putExtra(Intent.EXTRA_TEXT, url)
            }
        context.startActivitySafely(
            Intent.createChooser(intent, chooserTitle).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            },
        )
    }

    suspend fun loadSongs(item: YTItem): List<SongItem> {
        if (item is AlbumItem && item.id.startsWith("local_album_")) {
            return diskSongs.map { it.toSongItem() }.filter { it.album?.id == item.id }
        }
        if (item is ArtistItem) {
            val saved = diskSongs.filter { row -> row.orderedArtists.any { it.id == item.id } }
            if (saved.isNotEmpty()) return saved.map { it.toSongItem() }
        }
        if (item is PlaylistItem && item.isLocal) {
            return database
                .dao()
                .playlistSongs(item.id)
                .first()
                .map { it.song.toSongItem() }
        }
        return loadMediaItemSongs(item)
    }

    fun withSongs(
        item: YTItem,
        action: (List<SongItem>) -> Unit,
    ) {
        scope.launch {
            val songs =
                try {
                    loadSongs(item)
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    Toast.makeText(context, errorOccurredText, Toast.LENGTH_SHORT).show()
                    return@launch
                }
            if (songs.isNotEmpty()) action(songs)
        }
    }

    fun queue(
        item: YTItem,
        playNext: Boolean,
    ) {
        when {
            item is PlaylistItem && !item.isLocal -> playerConnection?.queuePlaylist(item.id, playNext)
            item is AlbumItem -> playerConnection?.queueAlbum(item.id, playNext)
            else -> withSongs(item) { songs -> playerConnection?.addToQueue(songs, playNext) }
        }
    }

    suspend fun loadAutoPlaylistSongs(type: String): List<SongItem> {
        val songs =
            when (type) {
                "liked" -> {
                    SongLikeState.likedSongs.ifEmpty {
                        database
                            .dao()
                            .likedSongsByCreateDateAsc()
                            .first()
                            .map { it.toSongItem() }
                    }
                }

                "downloaded" -> {
                    database
                        .dao()
                        .downloadedSongsByCreateDateAsc()
                        .first()
                        .map { it.toSongItem() }
                }

                "cached" -> {
                    loadOrderedCachedSongs(database)
                }

                "top100" -> {
                    database
                        .dao()
                        .mostPlayedSongs(0L, limit = 100)
                        .first()
                        .map { it.toSongItem() }
                }

                "uploaded" -> {
                    runCatching {
                        database.refreshUploadedSongs(GlobalYouTubeRepository.instance)
                    }.getOrElse {
                        database
                            .dao()
                            .uploadedSongsByNameAsc()
                            .first()
                            .map { it.toSongItem() }
                    }
                }

                else -> {
                    emptyList()
                }
            }
        return BlockedContent.filterSongs(songs)
    }

    fun withAutoPlaylistSongs(
        playlist: LibraryAutoPlaylist,
        action: (List<SongItem>) -> Unit,
    ) {
        scope.launch {
            val songs = runCatching { loadAutoPlaylistSongs(playlist.type) }.getOrDefault(emptyList())
            if (songs.isNotEmpty()) action(songs)
        }
    }

    fun queueAutoPlaylist(
        playlist: LibraryAutoPlaylist,
        playNext: Boolean,
    ) {
        withAutoPlaylistSongs(playlist) { songs ->
            playerConnection?.addToQueue(songs, playNext)
        }
    }

    DisposableEffect(context, rootActive) {
        if (!rootActive) return@DisposableEffect onDispose { }
        val connectivityManager = context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
        val mainHandler = Handler(Looper.getMainLooper())

        fun publishCurrentState() {
            mainHandler.post { networkAvailable = context.isInternetConnected() }
        }
        val callback =
            object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) = publishCurrentState()

                override fun onCapabilitiesChanged(
                    network: Network,
                    networkCapabilities: NetworkCapabilities,
                ) = publishCurrentState()

                override fun onLost(network: Network) = publishCurrentState()
            }
        connectivityManager.registerDefaultNetworkCallback(callback)
        onDispose {
            connectivityManager.unregisterNetworkCallback(callback)
            mainHandler.removeCallbacksAndMessages(null)
        }
    }

    LaunchedEffect(networkAvailable, rootActive) {
        if (!rootActive) return@LaunchedEffect
        if (!networkAvailable) {
            observedOffline = true
        } else if (observedOffline) {
            observedOffline = false
            viewModel.refresh(force = true)
        }
    }

    val onFilterChange: (LibraryFilter?) -> Unit = {
        selectedFilter = it
        Settings.shared.libraryFilter =
            when (it) {
                null -> LibraryFilterType.ALL
                LibraryFilter.TRACKS -> LibraryFilterType.TRACKS
                LibraryFilter.PLAYLISTS -> LibraryFilterType.PLAYLISTS
                LibraryFilter.ARTISTS -> LibraryFilterType.ARTISTS
                LibraryFilter.ALBUMS -> LibraryFilterType.ALBUMS
                LibraryFilter.PODCASTS -> LibraryFilterType.PODCASTS
            }
    }

    val content: @Composable () -> Unit = {
        if (selectedFilter == LibraryFilter.PODCASTS && !Settings.shared.hidePodcasts) {
            Column(
                modifier =
                    Modifier
                        .fillMaxSize()
                        .padding(top = topPadding),
            ) {
                val text = libraryContentText()
                ChipShelf(
                    options = LibraryFilter.entries,
                    selectedOption = selectedFilter,
                    onSelectionChange = onFilterChange,
                    label = { text.filterLabels.getValue(it) },
                    modifier = Modifier.padding(top = 1.dp),
                )
                if (fullSpotifyAccount) {
                    TextButton(onClick = onNavigateToSpotifyLibrary) {
                        Text(stringResource(Res.string.spotify_library))
                    }
                }
                PodcastLibraryScreen(
                    onNavigateToPodcast = onNavigateToPodcast,
                    onNavigateToArtist = onNavigateToArtist,
                    onNavigateToAutoPlaylist = onNavigateToAutoPlaylist ?: {},
                )
            }
        } else {
            LibraryContent(
                presentation = viewModel.presentation,
                headerAction =
                    if (fullSpotifyAccount) {
                        {
                            TextButton(onClick = onNavigateToSpotifyLibrary) {
                                Text(stringResource(Res.string.spotify_library))
                            }
                        }
                    } else {
                        null
                    },
                text = libraryContentText(),
                items = diskItems,
                autoPlaylists = autoPlaylists,
                hiddenItemKeys = hiddenItemKeys,
                isLoading = false,
                onRetry = { viewModel.refresh() },
                isGridView = isGridView,
                selectedFilter = selectedFilter,
                manualOrder = manualOrder,
                topPadding = topPadding,
                compactGrid = !isLandscape,
                onFilterChange = onFilterChange,
                onGridViewChange = {
                    Settings.shared.setLibraryGridView(gridFilter, it)
                },
                onManualOrderChange = {
                    manualOrder = it
                    Settings.shared.libraryManualOrder = it
                },
                onItemClick = { item ->
                    val isLocalAlbum = item is AlbumItem && item.id.startsWith("local_album_")
                    val isLocalArtist = item is ArtistItem && diskSongs.any { song ->
                        song.orderedArtists.any { it.id == item.id && it.isLocal }
                    }
                    if (isLocalAlbum || isLocalArtist) {
                        withSongs(item) { playerConnection?.playQueue(it, queueTitle = item.title, finite = true) }
                    } else handleItemClick(
                        item,
                        onNavigateToAlbum,
                        onNavigateToArtist,
                        onNavigateToPlaylist,
                        onNavigateToPodcast,
                        playerConnection,
                        scope,
                    )
                },
                onPlaySongs = { songs, index -> playerConnection?.playQueue(songs, index) },
                currentSongId = currentSong?.id,
                isPlaying = isPlaying,
                onAutoPlaylistClick = {
                    onNavigateToAutoPlaylist?.invoke(it)
                },
                onPlayAlbum = { album ->
                    withSongs(album) { songs ->
                        playerConnection?.playQueue(songs, queueTitle = album.title, finite = true)
                    }
                },
                searchQuery = searchQuery,
                isSearchOpen = isSearchOpen,
                onSearchQueryChange = {
                    searchQuery = it
                    viewModel.setSearchQuery(it)
                },
                onSearchToggle = { isSearchOpen = !isSearchOpen },
                contentMatchedSongs = contentMatchedSongs.filter { it.id in diskIds },
                contentSearchHasMore = contentSearchHasMore,
                onLoadMoreContentMatches = viewModel::loadMoreContentMatches,
                onSearchDescendingChange = viewModel::setSearchDescending,
                itemContainer = { hiddenItem, item, isGridView, onClick, itemContent ->
                    val content: @Composable () -> Unit = {
                        LibraryItemContainer(
                            isGridView = isGridView,
                            onMenuClick = { menuItem = hiddenItem to item },
                            modifier =
                                Modifier.combinedClickable(
                                    onClick = onClick,
                                    onLongClickLabel = moreOptionsLabel,
                                    onLongClick = { menuItem = hiddenItem to item },
                                ),
                            content = itemContent,
                        )
                    }
                    if (item is SongItem || item is AlbumItem || item is ArtistItem || item is PlaylistItem) {
                        SwipeGestureHandler(
                            onSwipeLeft = { queue(item, playNext = false) },
                            onSwipeRight = { queue(item, playNext = true) },
                            enabled =
                                playerConnection != null &&
                                    Settings.shared.swipeToSong &&
                                    ((item is SongItem && !item.isUnavailable && !isGridView) || searchQuery.isNotBlank()) &&
                                    !isGuestPlaybackLocked,
                            shape = gridCellShape(),
                            content = content,
                        )
                    } else {
                        content()
                    }
                },
                bottomPadding = miniPlayerInset,
                extraBottomPadding = 0.dp,
                scrollState = activeLibraryGridState,
            )
        }
    }

    menuItem?.takeIf { rootActive }?.let { (hiddenItem, item) ->
        val hideFromLibrary = {
            HiddenLibraryItems.hide(hiddenItem)
            Unit
        }
        val autoPlaylist = autoPlaylists.firstOrNull { item == null && it.type == hiddenItem.id }
        when {
            autoPlaylist != null -> {
                val playlistItem =
                    PlaylistItem(
                        id = "auto:${autoPlaylist.type}",
                        title = autoPlaylist.title,
                        thumbnail = null,
                        author = autoPlaylist.subtitle,
                    )
                PlaylistMenu(
                    playlist = playlistItem,
                    onDismiss = { menuItem = null },
                    onPlay = {
                        withAutoPlaylistSongs(
                            autoPlaylist,
                        ) { playerConnection?.playQueue(it, queueTitle = autoPlaylist.title, finite = true) }
                    },
                    onShuffle = {
                        withAutoPlaylistSongs(
                            autoPlaylist,
                        ) {
                            playerConnection?.shuffleQueue(it, queueTitle = autoPlaylist.title, finite = true)
                        }
                    },
                    onPlayNext = { queueAutoPlaylist(autoPlaylist, playNext = true) },
                    onAddToQueue = { queueAutoPlaylist(autoPlaylist, playNext = false) },
                    onHideFromLibrary = hideFromLibrary,
                    onExport = { autoPlaylistToExport = autoPlaylist },
                    fallbackIcon = autoPlaylist.icon,
                    loadSongs = { loadAutoPlaylistSongs(autoPlaylist.type) },
                )
            }

            item is SongItem -> {
                SongMenu(
                    song = item,
                    isLiked = SongLikeState.isLiked(item.id),
                    onDismiss = { menuItem = null },
                    onPlay = { playSong(item, playerConnection, scope) },
                    onStartRadio = { playerConnection?.startRadio(item) },
                    onPlayNext = { playerConnection?.addToQueue(item, playNext = true) },
                    onAddToQueue = { playerConnection?.addToQueue(item) },
                    onLike = { SongLikeState.toggleLike(item) },
                    onShare = {
                        scope.launch {
                            context.resolveMediaLink(item.id) { ShareUrls.song(item.id) }?.let { share(it, shareSongText) }
                        }
                    },
                    onGoToAlbum = item.album?.id?.let { albumId -> { onNavigateToAlbum(albumId) } },
                    onGoToArtist = onNavigateToArtist,
                    onHideFromLibrary = hideFromLibrary,
                )
            }

            item is AlbumItem -> {
                AlbumMenu(
                    album = item,
                    onDismiss = { menuItem = null },
                    onPlay = { playerConnection?.playAlbum(item.id, item.title) },
                    onShuffle = {
                        playerConnection?.playAlbum(item.id, item.title, shuffle = true)
                    },
                    onShare = {
                        scope.launch {
                            val url = context.resolveMediaLink(item.id) { ShareUrls.album(item.id) } ?: return@launch
                            share(url, shareAlbumText)
                        }
                    },
                    onPlayNext = { queue(item, playNext = true) },
                    onAddToQueue = { queue(item, playNext = false) },
                    onGoToArtist = onNavigateToArtist,
                    onHideFromLibrary = hideFromLibrary,
                    onExport = { exportItem = item },
                )
            }

            item is ArtistItem -> {
                ArtistMenu(
                    artist = item,
                    onDismiss = { menuItem = null },
                    onShuffle = {
                        withSongs(item) {
                            playerConnection?.shuffleQueue(it, queueTitle = item.title)
                        }
                    },
                    onShare = {
                        scope.launch {
                            val url = context.resolveMediaLink(item.id) { ShareUrls.artist(item.id) } ?: return@launch
                            share(url, shareArtistText)
                        }
                    },
                    onHideFromLibrary = hideFromLibrary,
                )
            }

            item is PlaylistItem -> {
                val isHistoryPlaylist = isHistoryPlaylistId(item.id)
                PlaylistMenu(
                    playlist = item,
                    onDismiss = { menuItem = null },
                    onPlay = {
                        if (item.isLocal) {
                            withSongs(item) { playerConnection?.playQueue(it, queueTitle = item.title, finite = true) }
                        } else {
                            playerConnection?.playPlaylist(item.id, item.title)
                        }
                    },
                    onShuffle = {
                        if (item.isLocal) {
                            withSongs(item) { playerConnection?.shuffleQueue(it, queueTitle = item.title, finite = true) }
                        } else {
                            playerConnection?.playPlaylist(item.id, item.title, shuffle = true)
                        }
                    },
                    onShare =
                        item.takeUnless { it.isLocal }?.let {
                            {
                                share(
                                    ShareUrls.playlist(item.id),
                                    sharePlaylistText,
                                )
                            }
                        },
                    onPlayNext = { queue(item, playNext = true) },
                    onAddToQueue = { queue(item, playNext = false) },
                    onRename =
                        item.takeIf { it.isEditable }?.let { playlist ->
                            {
                                renameName = playlist.title
                                playlistToRename = playlist
                            }
                        },
                    onDelete = { deleteConfirmation.open(item) }.takeUnless { isHistoryPlaylist },
                    onHideFromLibrary = hideFromLibrary.takeUnless { isHistoryPlaylist },
                    onExport = { exportItem = item },
                    loadSongs = { loadSongs(item) },
                )
            }

            item is PodcastItem -> {
                PodcastMenu(
                    podcast = item,
                    onDismiss = { menuItem = null },
                    onPlay = { withSongs(item) { playerConnection?.playQueue(it, queueTitle = item.title, finite = true) } },
                    onShuffle = {
                        withSongs(item) {
                            playerConnection?.shuffleQueue(it, queueTitle = item.title, finite = true)
                        }
                    },
                    onShare = { share(ShareUrls.podcast(item.id), sharePodcastText) },
                    onPlayNext = { queue(item, playNext = true) },
                    onAddToQueue = { queue(item, playNext = false) },
                    onRemoveFromLibrary = hideFromLibrary,
                )
            }

            else -> {
                AdaptiveModalBottomSheet(onDismissRequest = { menuItem = null }) {
                    Column(Modifier.fillMaxWidth().padding(horizontal = 12.dp).padding(bottom = 24.dp)) {
                        ListItem(
                            leadingContent = { Icon(HikariIcons.Filled.VisibilityOff, contentDescription = null) },
                            modifier =
                                Modifier
                                    .tvFocusHighlight(RoundedCornerShape(12.dp))
                                    .clickable {
                                        hideFromLibrary()
                                        menuItem = null
                                    }.padding(horizontal = 4.dp),
                            elevation = ListItemDefaults.elevation(elevation = 0.dp),
                        ) { Text(stringResource(Res.string.hide_from_library)) }
                    }
                }
            }
        }
    }

    exportItem?.takeIf { rootActive }?.let { item ->
        CollectionExportDialog(
            title = item.title,
            onDismiss = { exportItem = null },
            loadSongs = {
                if (item is PlaylistItem && !item.isLocal) {
                    GlobalYouTubeRepository.instance
                        .getPlaylistResult(item.id)
                        .getOrThrow()
                        .playlistSongs()
                } else {
                    loadSongs(item)
                }
            },
        )
    }

    autoPlaylistToExport?.takeIf { rootActive }?.let { playlist ->
        CollectionExportDialog(
            title = playlist.title,
            onDismiss = { autoPlaylistToExport = null },
            loadSongs = { loadAutoPlaylistSongs(playlist.type) },
        )
    }

    Box(modifier = Modifier.fillMaxSize()) {
        if (LocalIsTv.current) {
            Box(Modifier.fillMaxSize()) { content() }
        } else {
            var userRefreshing by remember { mutableStateOf(false) }
            val isLoadingNow by rememberUpdatedState(uiState.isRefreshing)
            LaunchedEffect(userRefreshing) {
                if (!userRefreshing) return@LaunchedEffect
                withTimeoutOrNull(1_500L) { snapshotFlow { isLoadingNow }.first { it } }
                snapshotFlow { isLoadingNow }.first { !it }
                userRefreshing = false
            }
            val refreshState = rememberPullToRefreshState()
            PullToRefreshBox(
                isRefreshing = userRefreshing,
                onRefresh = {
                    userRefreshing = true
                    if (networkAvailable && !isLoadingNow) viewModel.refresh()
                },
                state = refreshState,
                indicator = {
                    RefreshIndicator(
                        state = refreshState,
                        isRefreshing = userRefreshing,
                        modifier = Modifier.align(Alignment.TopCenter).padding(top = topPadding),
                    )
                },
                modifier = Modifier.fillMaxSize(),
            ) { content() }
        }

        ScrollingAddButton(
            label = stringResource(Res.string.new_playlist),
            onClick = { showNewPlaylistMenu = true },
            state = rememberScrollingFabState(activeLibraryGridState),
            modifier =
                Modifier
                    .align(Alignment.BottomEnd)
                    .padding(end = 16.dp, bottom = floatingActionsBottomInset.value + 16.dp),
        ) {
            FabMenuPopup(
                expanded = rootActive && showNewPlaylistMenu,
                onDismissRequest = { showNewPlaylistMenu = false },
            ) {
                DropdownMenuGroup(shapes = MenuDefaults.groupShape(0, 1)) {
                    DropdownMenuItem(
                        modifier = Modifier.tvFocusHighlight(groupedMenuItemShapes(0, 2).shape).navigationPopupSource(),
                        text = { Text(stringResource(Res.string.create_playlist)) },
                        shape = groupedMenuItemShapes(0, 2).shape,
                        onClick = {
                            showNewPlaylistMenu = false
                            remoteCreationAvailable = GlobalYouTubeRepository.instance.canManagePlaylists()
                            createLocally = !remoteCreationAvailable
                            showCreateDialog = true
                        },
                    )
                    DropdownMenuItem(
                        modifier = Modifier.tvFocusHighlight(groupedMenuItemShapes(1, 2).shape),
                        text = { Text(stringResource(Res.string.import_playlist)) },
                        shape = groupedMenuItemShapes(1, 2).shape,
                        onClick = {
                            showNewPlaylistMenu = false
                            onNavigateToPlaylistImport()
                        },
                    )
                }
            }
        }
    }

    PopupVisibility(visible = rootActive && showCreateDialog) {
        PlaylistNameDialog(
            title = stringResource(Res.string.create_playlist),
            confirmLabel = stringResource(Res.string.create_playlist),
            value = createName,
            onValueChange = { createName = it },
            onDismiss = { showCreateDialog = false },
            destination = {
                if (remoteCreationAvailable) {
                    Row(
                        modifier =
                            Modifier.fillMaxWidth().toggleable(
                                value = createLocally,
                                role = Role.Checkbox,
                                onValueChange = { createLocally = it },
                            ),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Checkbox(checked = createLocally, onCheckedChange = null)
                        Text(stringResource(Res.string.local_playlist))
                    }
                }
                if (!remoteCreationAvailable || !createLocally) {
                    Text(
                        stringResource(
                            if (createLocally) Res.string.local_playlist else Res.string.android_auto_youtube_playlist,
                        ),
                    )
                }
            },
        ) {
            val name = createName
            val local = createLocally
            showCreateDialog = false
            createName = ""
            viewModel.createPlaylist(name, local) { result ->
                result
                    .onSuccess { id ->
                        navigationScope.launch {
                            if (currentRootActive) onNavigateToPlaylist(id, null)
                        }
                    }.onFailure {
                        if (currentRootActive) Toast.makeText(context, errorOccurredText, Toast.LENGTH_SHORT).show()
                    }
            }
        }
    }
    playlistToRename?.takeIf { rootActive }?.let { playlist ->
        PlaylistNameDialog(
            title = stringResource(Res.string.rename_playlist),
            confirmLabel = stringResource(Res.string.rename),
            value = renameName,
            onValueChange = { renameName = it },
            onDismiss = { playlistToRename = null },
        ) {
            viewModel.renamePlaylist(playlist, renameName) {}
            playlistToRename = null
        }
    }
    deleteConfirmation.request?.takeIf { rootActive }?.let { request ->
        val playlist = request.playlist
        val deletesPlaylist = playlist.isLocal || playlist.isEditable
        AlertDialog(
            onDismissRequest = { deleteConfirmation.dismiss(request) },
            title = {
                Text(
                    if (deletesPlaylist) stringResource(Res.string.delete_playlist_question) else playlist.title,
                )
            },
            text = {
                Text(
                    stringResource(if (deletesPlaylist) Res.string.action_cannot_be_undone else Res.string.remove_from_library),
                )
            },
            confirmButton = {
                TextButton(
                    enabled = !deleteConfirmation.isSubmitting(request),
                    onClick = {
                        deleteConfirmation.confirm(request, viewModel::deletePlaylist) {
                            if (currentRootActive) {
                                Toast.makeText(context, errorOccurredText, Toast.LENGTH_SHORT).show()
                            }
                        }
                    },
                    shapes = ButtonDefaults.shapes(),
                ) {
                    Text(stringResource(if (deletesPlaylist) Res.string.delete else Res.string.remove_from_library))
                }
            },
            dismissButton = {
                TextButton(
                    onClick = { deleteConfirmation.dismiss(request) },
                    shapes = ButtonDefaults.shapes(),
                ) { Text(stringResource(Res.string.cancel)) }
            },
        )
    }
}

@Composable
private fun PlaylistNameDialog(
    title: String,
    confirmLabel: String,
    value: String,
    onValueChange: (String) -> Unit,
    onDismiss: () -> Unit,
    destination: @Composable () -> Unit = {},
    onConfirm: () -> Unit,
) {
    val isTv = LocalIsTv.current
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            val focusManager = LocalFocusManager.current
            val keyboardController = LocalSoftwareKeyboardController.current
            var tvKeyboardRequested by remember { mutableStateOf(false) }
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value,
                    onValueChange,
                    label = { Text(stringResource(Res.string.playlist_name)) },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(showKeyboardOnFocus = !isTv || tvKeyboardRequested),
                    modifier =
                        Modifier.onFocusChanged { if (!it.isFocused) tvKeyboardRequested = false }.onPreviewKeyEvent { event ->
                            if (!isTv) return@onPreviewKeyEvent false
                            when (event.key) {
                                Key.DirectionCenter, Key.Enter -> {
                                    if (event.type == KeyEventType.KeyUp) {
                                        tvKeyboardRequested = true
                                        keyboardController?.show()
                                    }
                                    true
                                }

                                Key.DirectionDown, Key.DirectionRight, Key.DirectionUp, Key.DirectionLeft -> {
                                    if (event.type == KeyEventType.KeyDown) {
                                        keyboardController?.hide()
                                        focusManager.moveFocus(
                                            if (event.key == Key.DirectionDown ||
                                                event.key == Key.DirectionRight
                                            ) {
                                                FocusDirection.Next
                                            } else {
                                                FocusDirection.Previous
                                            },
                                        )
                                    }
                                    true
                                }

                                else -> {
                                    false
                                }
                            }
                        },
                )
                destination()
            }
        },
        confirmButton = {
            TextButton(
                enabled = value.isNotBlank(),
                onClick = onConfirm,
                modifier = Modifier.tvFocusHighlight(CircleShape),
                shapes = ButtonDefaults.shapes(),
            ) { Text(confirmLabel) }
        },
        dismissButton = {
            TextButton(onClick = onDismiss, modifier = Modifier.tvFocusHighlight(CircleShape), shapes = ButtonDefaults.shapes()) {
                Text(stringResource(Res.string.cancel))
            }
        },
    )
}
