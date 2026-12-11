package io.github.shizum4.hikarimusic.android.ui.screens

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.shizum4.hikarimusic.android.LocalMiniPlayerBottomInset
import io.github.shizum4.hikarimusic.android.links.SpotifyLinks
import io.github.shizum4.hikarimusic.android.playback.LocalPlayerConnection
import io.github.shizum4.hikarimusic.android.spotify.SpotifyLibraryEntry
import io.github.shizum4.hikarimusic.android.spotify.SpotifyPlayback
import io.github.shizum4.hikarimusic.android.ui.component.tabContentTopPadding
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.add
import io.github.shizum4.hikarimusic.shared.generated.resources.add_to_library
import io.github.shizum4.hikarimusic.shared.generated.resources.add_to_playlist
import io.github.shizum4.hikarimusic.shared.generated.resources.albums
import io.github.shizum4.hikarimusic.shared.generated.resources.artists
import io.github.shizum4.hikarimusic.shared.generated.resources.back
import io.github.shizum4.hikarimusic.shared.generated.resources.cancel
import io.github.shizum4.hikarimusic.shared.generated.resources.library_empty
import io.github.shizum4.hikarimusic.shared.generated.resources.liked_songs
import io.github.shizum4.hikarimusic.shared.generated.resources.loading
import io.github.shizum4.hikarimusic.shared.generated.resources.more_options
import io.github.shizum4.hikarimusic.shared.generated.resources.playlists
import io.github.shizum4.hikarimusic.shared.generated.resources.refresh
import io.github.shizum4.hikarimusic.shared.generated.resources.remove
import io.github.shizum4.hikarimusic.shared.generated.resources.remove_from_library
import io.github.shizum4.hikarimusic.shared.generated.resources.remove_from_playlist
import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_library
import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_library_edit_error
import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_library_invalid_link
import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_library_invalid_track_link
import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_library_link
import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_library_load_error
import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_library_updated
import io.github.shizum4.hikarimusic.shared.generated.resources.unknown
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.settings.BlockedContent
import io.github.shizum4.hikarimusic.shared.ui.icons.HikariIcons
import io.github.shizum4.hikarimusic.shared.ui.navigation.LocalRootContentActive
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import org.jetbrains.compose.resources.StringResource
import org.jetbrains.compose.resources.stringResource

private enum class SpotifySection(
    val view: String,
    val label: StringResource,
) {
    LikedSongs("liked", Res.string.liked_songs),
    Playlists("playlists", Res.string.playlists),
    Albums("albums", Res.string.albums),
    Artists("artists", Res.string.artists),
}

private data class SpotifyRemoval(
    val uri: String,
    val title: String,
    val playlist: String? = null,
    val occurrence: Int = 0,
)

@Composable
internal fun SpotifyLibraryScreen(
    spotify: SpotifyPlayback,
    onBack: () -> Unit,
) {
    val enabled by spotify.fullAccountEnabled.collectAsStateWithLifecycle()
    if (!enabled) {
        LaunchedEffect(Unit) { onBack() }
        return
    }
    val active = LocalRootContentActive.current
    val player = LocalPlayerConnection.current
    val filterVersion by BlockedContent.version.collectAsStateWithLifecycle()
    var section by remember { mutableStateOf<SpotifySection?>(null) }
    var selected by remember { mutableStateOf<SpotifyLibraryEntry?>(null) }
    var refresh by remember { mutableIntStateOf(0) }
    val view = selected?.uri ?: section?.view
    val showingSongs = selected != null || section == SpotifySection.LikedSongs
    var entries by remember(view) { mutableStateOf<List<SpotifyLibraryEntry>?>(null) }
    var songs by remember(view) { mutableStateOf<List<SongItem>?>(null) }
    var failed by remember(view) { mutableStateOf(false) }
    var loading by remember(view) { mutableStateOf(view != null) }

    val scope = rememberCoroutineScope()
    var editing by remember { mutableStateOf(false) }
    var editStatus by remember { mutableStateOf<StringResource?>(null) }
    var addDialog by remember { mutableStateOf(false) }
    var removal by remember { mutableStateOf<SpotifyRemoval?>(null) }
    val playlist = selected?.takeIf { it.canEdit && it.uri.startsWith("spotify:playlist:") }?.uri

    fun edit(action: suspend () -> Unit) {
        if (editing) return
        editing = true
        editStatus = null
        scope.launch {
            try {
                action()
                editStatus = Res.string.spotify_library_updated
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                editStatus = Res.string.spotify_library_edit_error
            } finally {
                refresh++
                editing = false
            }
        }
    }

    fun back() {
        if (editing) return
        editStatus = null
        when {
            selected != null -> selected = null
            section != null -> section = null
            else -> onBack()
        }
    }
    BackHandler(enabled = active, onBack = ::back)

    LaunchedEffect(active, view, refresh) {
        if (!active || view == null) return@LaunchedEffect
        loading = true
        failed = false
        try {
            if (showingSongs) {
                songs = spotify.librarySongs(view)
            } else {
                entries = spotify.libraryEntries(view)
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            failed = true
        } finally {
            loading = false
        }
    }

    if (addDialog) {
        SpotifyAddDialog(
            playlist = playlist != null,
            onDismiss = { addDialog = false },
            onAdd = { uri ->
                addDialog = false
                edit { spotify.editLibrary(uri, saved = true, playlist = playlist) }
            },
        )
    }
    removal?.let { item ->
        AlertDialog(
            onDismissRequest = { removal = null },
            title = {
                Text(stringResource(if (item.playlist == null) Res.string.remove_from_library else Res.string.remove_from_playlist))
            },
            text = { Text(item.title) },
            confirmButton = {
                TextButton(onClick = {
                    removal = null
                    edit { spotify.editLibrary(item.uri, saved = false, playlist = item.playlist, occurrence = item.occurrence) }
                }) { Text(stringResource(Res.string.remove)) }
            },
            dismissButton = {
                TextButton(onClick = { removal = null }) { Text(stringResource(Res.string.cancel)) }
            },
        )
    }

    val playable = remember(songs, filterVersion) { songs.orEmpty().filterNot { BlockedContent.isBlocked(it) } }
    val unknown = stringResource(Res.string.unknown)
    val title = selected?.let { it.title ?: unknown } ?: stringResource(section?.label ?: Res.string.spotify_library)
    Column(
        Modifier
            .fillMaxSize()
            .padding(top = tabContentTopPadding(), bottom = LocalMiniPlayerBottomInset.current),
    ) {
        Row {
            TextButton(enabled = !editing, onClick = ::back) { Text(stringResource(Res.string.back)) }
            if (view != null) {
                TextButton(enabled = !loading && !editing, onClick = {
                    editStatus = null
                    refresh++
                }) {
                    Text(stringResource(Res.string.refresh))
                }
            }
            if (selected == null || playlist != null) {
                TextButton(enabled = !editing, onClick = { addDialog = true }) { Text(stringResource(Res.string.add)) }
            }
        }
        val status = if (editing) Res.string.loading else editStatus
        if (status != null) {
            ListItem(headlineContent = { Text(stringResource(status)) })
        }
        key(view) {
            LazyColumn {
                item { ListItem(headlineContent = { Text(title) }) }
                if (loading) {
                    item { ListItem(headlineContent = { Text(stringResource(Res.string.loading)) }) }
                }
                if (failed) {
                    item { ListItem(headlineContent = { Text(stringResource(Res.string.spotify_library_load_error)) }) }
                }
                when {
                    section == null -> {
                        items(SpotifySection.entries) { option ->
                            ListItem(
                                headlineContent = { Text(stringResource(option.label)) },
                                modifier = Modifier.clickable { section = option },
                            )
                        }
                    }

                    showingSongs -> {
                        itemsIndexed(playable) { index, song ->
                            ListItem(
                                headlineContent = { Text(song.title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                                supportingContent = { Text(song.artists.joinToString(", ") { it.name }) },
                                trailingContent = {
                                    val uri = "spotify:track:${song.id.removePrefix("spotify:")}"
                                    SpotifyRowMenu(enabled = !editing && !loading && !failed) { dismiss ->
                                        if (section == SpotifySection.LikedSongs || playlist != null) {
                                            val label =
                                                if (playlist == null) Res.string.remove_from_library else Res.string.remove_from_playlist
                                            DropdownMenuItem(text = { Text(stringResource(label)) }, onClick = {
                                                dismiss()
                                                val occurrence = playable.subList(0, index).count { it.id == song.id }
                                                removal = SpotifyRemoval(uri, song.title, playlist, occurrence)
                                            })
                                        }
                                        if (section != SpotifySection.LikedSongs) {
                                            DropdownMenuItem(text = { Text(stringResource(Res.string.add_to_library)) }, onClick = {
                                                dismiss()
                                                edit { spotify.editLibrary(uri, saved = true) }
                                            })
                                        }
                                    }
                                },
                                modifier =
                                    Modifier.clickable(enabled = player != null) {
                                        player?.playQueue(playable, index, title, finite = true)
                                    },
                            )
                        }
                    }

                    else -> {
                        items(entries.orEmpty(), key = { it.uri }) { entry ->
                            ListItem(
                                headlineContent = { Text(entry.title ?: unknown) },
                                modifier = Modifier.clickable { selected = entry },
                                trailingContent = {
                                    SpotifyRowMenu(enabled = !editing && !loading && !failed) { dismiss ->
                                        DropdownMenuItem(text = { Text(stringResource(Res.string.remove_from_library)) }, onClick = {
                                            dismiss()
                                            removal = SpotifyRemoval(entry.uri, entry.title ?: unknown)
                                        })
                                    }
                                },
                            )
                        }
                    }
                }
                val empty = if (showingSongs) songs != null && playable.isEmpty() else entries?.isEmpty() == true
                if (!loading && !failed && empty) {
                    item { ListItem(headlineContent = { Text(stringResource(Res.string.library_empty)) }) }
                }
            }
        }
    }
}

@Composable
private fun SpotifyRowMenu(
    enabled: Boolean,
    content: @Composable (() -> Unit) -> Unit,
) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        IconButton(enabled = enabled, onClick = { expanded = true }) {
            Icon(HikariIcons.Filled.MoreVert, contentDescription = stringResource(Res.string.more_options))
        }
        DropdownMenu(expanded = expanded && enabled, onDismissRequest = { expanded = false }) {
            content { expanded = false }
        }
    }
}

@Composable
private fun SpotifyAddDialog(
    playlist: Boolean,
    onDismiss: () -> Unit,
    onAdd: (String) -> Unit,
) {
    var link by remember { mutableStateOf("") }
    var resolving by remember { mutableStateOf(false) }
    var invalid by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(if (playlist) Res.string.add_to_playlist else Res.string.add_to_library)) },
        text = {
            OutlinedTextField(
                value = link,
                onValueChange = {
                    link = it
                    invalid = false
                },
                label = { Text(stringResource(Res.string.spotify_library_link)) },
                enabled = !resolving,
                singleLine = true,
                isError = invalid,
                supportingText = {
                    if (invalid) {
                        Text(
                            stringResource(
                                if (playlist) Res.string.spotify_library_invalid_track_link else Res.string.spotify_library_invalid_link,
                            ),
                        )
                    }
                },
            )
        },
        confirmButton = {
            TextButton(
                enabled = !resolving && link.isNotBlank(),
                onClick = {
                    resolving = true
                    scope.launch {
                        val uri =
                            try {
                                SpotifyLinks.libraryUri(link)
                            } catch (cancelled: CancellationException) {
                                throw cancelled
                            } catch (_: Exception) {
                                null
                            } finally {
                                resolving = false
                            }
                        if (uri != null && (!playlist || uri.startsWith("spotify:track:"))) onAdd(uri) else invalid = true
                    }
                },
            ) { Text(stringResource(Res.string.add)) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(Res.string.cancel)) } },
    )
}
