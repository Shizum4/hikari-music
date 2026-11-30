package io.github.shizum4.hikarimusic.shared.settings

import io.github.shizum4.hikarimusic.shared.model.SortDirection
import kotlinx.serialization.Serializable

@Serializable
data class LibrarySorting(
    val sort: LibraryContentSort,
    val direction: SortDirection,
)
