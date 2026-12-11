package com.mochyy.mochymusic.ui.screens.library

import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.hilt.lifecycle.viewmodel.compose.hiltViewModel
import androidx.navigation.NavController
import com.mochyy.mochymusic.LocalPlayerAwareWindowInsets
import com.mochyy.mochymusic.LocalPlayerConnection
import com.mochyy.mochymusic.R
import com.mochyy.mochymusic.constants.ProfilePicUriKey
import com.mochyy.mochymusic.extensions.toMediaItem
import com.mochyy.mochymusic.playback.queues.ListQueue
import com.mochyy.mochymusic.ui.component.CreatePlaylistDialog
import com.mochyy.mochymusic.ui.component.GlassState
import com.mochyy.mochymusic.ui.component.LikedCover
import com.mochyy.mochymusic.ui.component.LocalMenuState
import com.mochyy.mochymusic.ui.menu.AlbumMenu
import com.mochyy.mochymusic.ui.menu.ArtistMenu
import com.mochyy.mochymusic.ui.menu.PlaylistMenu
import com.mochyy.mochymusic.ui.menu.SongMenu
import com.mochyy.mochymusic.ui.screens.profiles.rememberProfilePopupAnchor
import com.mochyy.mochymusic.ui.screens.search.SearchAvatar
import com.mochyy.mochymusic.ui.screens.search.SearchHorizontalPadding
import com.mochyy.mochymusic.ui.screens.search.rememberCollapseProgress
import com.mochyy.mochymusic.ui.theme.RoundedCornerShape
import com.mochyy.mochymusic.utils.rememberPreference
import com.mochyy.mochymusic.viewmodels.LibraryHomeViewModel
import com.mochyy.mochymusic.viewmodels.LibraryImportViewModel

private enum class LibrarySection(val label: Int) {
    Playlists(R.string.playlists),
    Albums(R.string.albums),
    Artists(R.string.artists),
    Songs(R.string.hikari_library_songs_downloads),
}

@Composable
fun LibraryHomeScreen(navController: NavController, modifier: Modifier = Modifier, pureBlack: Boolean = false) {
    val viewModel: LibraryHomeViewModel = hiltViewModel()
    val imports: LibraryImportViewModel = hiltViewModel()
    val menu = LocalMenuState.current
    val player = LocalPlayerConnection.current
    val scope = rememberCoroutineScope()
    val playlists by viewModel.playlists.collectAsState()
    val albums by viewModel.albums.collectAsState()
    val artists by viewModel.artists.collectAsState()
    val songs by viewModel.songs.collectAsState()
    val liked by viewModel.likedSongs.collectAsState()
    val inferredArchiveIds by viewModel.likesArchiveIds.collectAsState()
    val local by viewModel.local.songs.collectAsState()
    val legacyDownloads by viewModel.legacyDownloadIds.collectAsState()
    val legacySongs by viewModel.legacyDownloadSongs.collectAsState()
    val downloads by imports.downloads.collectAsState()
    val localImports by imports.localImports.collectAsState()
    val nowPlaying = player?.mediaMetadata?.collectAsState()
    val playing = player?.isEffectivelyPlaying?.collectAsState()

    var section by rememberSaveable { mutableStateOf(LibrarySection.Playlists) }
    var onlyDownloads by rememberSaveable { mutableStateOf(false) }
    var showCreate by rememberSaveable { mutableStateOf(false) }
    var showLikesArchives by rememberSaveable { mutableStateOf(false) }
    var query by remember { mutableStateOf(TextFieldValue()) }
    val search = query.text.trim()
    fun matches(title: String) = title.contains(search, ignoreCase = true)

    val listState = rememberLazyListState()
    val collapse = rememberCollapseProgress(listState)
    val glass = remember { GlassState() }
    val (picture) = rememberPreference(ProfilePicUriKey, "")
    val likedTitle = stringResource(R.string.liked_songs)
    val songsTitle = stringResource(if (onlyDownloads) R.string.filter_downloaded else R.string.songs)
    val bottomInset = LocalPlayerAwareWindowInsets.current.asPaddingValues().calculateBottomPadding()
    val (likesArchives, savedPlaylists) = playlists.partition { playlist ->
        isBuiltInLikes(playlist.id) || isBuiltInLikes(playlist.playlist.browseId) || playlist.id in inferredArchiveIds
    }
    if (showLikesArchives) {
        AlertDialog(
            onDismissRequest = { showLikesArchives = false },
            title = { Text(stringResource(R.string.hikari_saved_likes_playlists)) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    likesArchives.forEach { playlist ->
                        TextButton(onClick = {
                            showLikesArchives = false
                            navController.navigate("local_playlist/${playlist.id}")
                        }) { Text(playlist.playlist.name) }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { showLikesArchives = false }) { Text(stringResource(android.R.string.ok)) }
            },
        )
    }

    if (showCreate) CreatePlaylistDialog(onDismiss = { showCreate = false }, allowSyncing = false)

    BoxWithConstraints(modifier.fillMaxSize()) {
        val columns = if (maxWidth >= 630.dp) 4 else if (maxWidth >= 400.dp) 3 else 2
        LibraryScaffold(
            title = stringResource(R.string.filter_library),
            subtitle = null,
            searchPlaceholder = stringResource(R.string.library_all_search),
            query = query,
            onQueryChange = { query = it },
            listState = listState,
            glassState = glass,
            collapseProvider = { collapse.value },
            pureBlack = pureBlack,
            trailing = {
                val (anchor, open) = rememberProfilePopupAnchor("library", navController, menu, showEditHome = false)
                SearchAvatar(imageUrl = picture.ifBlank { null }, onClick = open, modifier = anchor)
            },
            bottomInset = bottomInset,
        ) {
            item(key = "sections") {
                Row(
                    Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = SearchHorizontalPadding),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    LibrarySection.entries.forEach { option ->
                        FilterChip(
                            selected = section == option,
                            onClick = { section = option },
                            label = { Text(stringResource(option.label)) },
                        )
                    }
                }
            }
            when (section) {
                LibrarySection.Playlists -> {
                    item(key = "playlist_actions") {
                        Row(Modifier.padding(horizontal = SearchHorizontalPadding)) {
                            TextButton(onClick = { showCreate = true }) { Text(stringResource(R.string.create_playlist)) }
                            TextButton(onClick = { menu.showLibraryImportSheet() }) { Text(stringResource(R.string.lib_picker_add_music)) }
                        }
                    }
                    val tiles = buildList {
                        if (matches(likedTitle)) add(PlaylistTile("liked", likedTitle, liked.size, null, true))
                        savedPlaylists.filter { matches(it.playlist.name) }.forEach { playlist ->
                            add(PlaylistTile(playlist.id, playlist.playlist.name, playlist.songCount, playlist.thumbnails.firstOrNull()))
                        }
                    }
                    if (tiles.isEmpty()) item { LibraryEmptyState() }
                    val byId = savedPlaylists.associateBy { it.id }
                    items(tiles.chunked(columns), key = { "playlist:${it.first().id}" }) { row ->
                        Row(
                            Modifier.fillMaxWidth().padding(horizontal = SearchHorizontalPadding, vertical = 6.dp),
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            row.forEach { tile ->
                                val playlist = byId[tile.id]
                                PlaylistGridTile(
                                    tile = tile,
                                    modifier = Modifier.weight(1f),
                                    open = {
                                        navController.navigate(if (tile.liked) "auto_playlist/liked" else "local_playlist/${tile.id}")
                                    },
                                    longPress = when {
                                        tile.liked && likesArchives.isNotEmpty() -> ({ showLikesArchives = true })
                                        playlist != null -> ({
                                            menu.show { PlaylistMenu(playlist = playlist, coroutineScope = scope, onDismiss = menu::dismiss, navController = navController) }
                                        })
                                        else -> null
                                    },
                                )
                            }
                            repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
                        }
                    }
                }
                LibrarySection.Albums -> {
                    val visible = albums.filter { matches(it.title) }
                    if (visible.isEmpty()) item { LibraryEmptyState() }
                    items(visible, key = { "album:${it.id}" }) { album ->
                        LibraryListRow(
                            title = album.title,
                            subtitle = album.artists.joinToString { it.name }.ifBlank { null },
                            thumbnailUrl = album.album.thumbnailUrl,
                            onClick = { navController.navigate("album/${album.id}") },
                            onLongClick = { menu.show { AlbumMenu(originalAlbum = album, navController = navController, onDismiss = menu::dismiss) } },
                            sharedElementKey = "album-${album.id}",
                        )
                    }
                }
                LibrarySection.Artists -> {
                    val visible = artists.filter { matches(it.title) }
                    if (visible.isEmpty()) item { LibraryEmptyState() }
                    items(visible, key = { "artist:${it.id}" }) { artist ->
                        LibraryListRow(
                            title = artist.title,
                            subtitle = pluralStringResource(R.plurals.lib_song_count, artist.songCount, artist.songCount),
                            thumbnailUrl = artist.artist.thumbnailUrl,
                            round = true,
                            onClick = { navController.navigate("artist/${artist.id}") },
                            onLongClick = { menu.show { ArtistMenu(originalArtist = artist, coroutineScope = scope, onDismiss = menu::dismiss) } },
                        )
                    }
                }
                LibrarySection.Songs -> {
                    item(key = "song_modes") {
                        Row(Modifier.padding(horizontal = SearchHorizontalPadding), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            FilterChip(!onlyDownloads, { onlyDownloads = false }, { Text(stringResource(R.string.songs)) })
                            FilterChip(onlyDownloads, { onlyDownloads = true }, { Text(stringResource(R.string.filter_downloaded)) })
                        }
                    }
                    if (downloads.items.isNotEmpty()) item(key = "downloads_progress") {
                        LibraryProgressCard(stringResource(TransferKind.Downloads.title), downloads, { menu.showTransferSheet(TransferKind.Downloads, imports) })
                    }
                    if (localImports.items.isNotEmpty()) item(key = "imports_progress") {
                        LibraryProgressCard(stringResource(TransferKind.LocalImport.title), localImports, { menu.showTransferSheet(TransferKind.LocalImport, imports) })
                    }
                    val visible = (songs + liked + local + legacySongs).distinctBy { it.id }.filter { song ->
                        (!onlyDownloads || song.song.isDownloaded || song.id in legacyDownloads) &&
                            (matches(song.title) || song.artists.any { matches(it.name) })
                    }
                    if (visible.isEmpty()) item { LibraryEmptyState() }
                    items(visible, key = { "song:${it.id}" }) { song ->
                        LibraryListRow(
                            title = song.title,
                            subtitle = song.artists.joinToString { it.name }.ifBlank { null },
                            thumbnailUrl = song.song.thumbnailUrl,
                            songId = song.id,
                            isActive = nowPlaying?.value?.id == song.id,
                            isPlaying = playing?.value == true,
                            onClick = {
                                player?.playQueue(ListQueue(title = songsTitle, items = visible.map { it.toMediaItem() }, startIndex = visible.indexOf(song)))
                            },
                            onLongClick = { menu.show { SongMenu(originalSong = song, navController = navController, onDismiss = menu::dismiss) } },
                        )
                    }
                }
            }
        }
    }
}

internal fun isBuiltInLikes(id: String?): Boolean =
    id == "LP_LIKED" || id == "auto:liked" || id == "LM" || id == "VLLM" || id?.startsWith("LM:") == true

private data class PlaylistTile(val id: String, val title: String, val count: Int, val cover: String?, val liked: Boolean = false)

@Composable
private fun PlaylistGridTile(tile: PlaylistTile, modifier: Modifier, open: () -> Unit, longPress: (() -> Unit)?) {
    Column(modifier.clip(RoundedCornerShape(12.dp)).combinedClickable(onClick = open, onLongClick = longPress)) {
        val art = Modifier.fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(12.dp))
        if (tile.liked) LikedCover(art) else LibraryGridArtwork(tile.cover, art)
        Spacer(Modifier.height(7.dp))
        Text(tile.title, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleSmall)
        Text(
            pluralStringResource(R.plurals.lib_song_count, tile.count, tile.count),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodySmall,
        )
    }
}
