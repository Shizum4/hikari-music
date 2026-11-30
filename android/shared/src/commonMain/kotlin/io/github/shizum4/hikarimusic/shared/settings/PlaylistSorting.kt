package io.github.shizum4.hikarimusic.shared.settings

import io.github.shizum4.hikarimusic.shared.model.CollectionSort
import io.github.shizum4.hikarimusic.shared.model.PlaylistSongSort
import io.github.shizum4.hikarimusic.shared.model.SortDirection
import kotlinx.serialization.Serializable

@Serializable
data class SavedPlaylistSongSorting(
    val sort: PlaylistSongSort,
    val direction: SortDirection,
)

@Serializable
data class SavedPlaylistCollectionSorting(
    val sort: CollectionSort,
    val direction: SortDirection,
)
