package io.github.shizum4.hikarimusic.shared.api

import io.github.shizum4.hikarimusic.shared.model.ArtistPageResult
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.model.YTItem
import io.github.shizum4.hikarimusic.shared.model.isPodcast
import io.github.shizum4.hikarimusic.shared.model.isVideoSong
import io.github.shizum4.hikarimusic.shared.settings.BlockedContent

import io.github.shizum4.hikarimusic.shared.soundcloud.isSoundCloud

internal suspend fun loadArtistSongs(
    page: ArtistPageResult,
    loadItems: suspend (String, String?) -> List<YTItem>,
): List<SongItem> {
    val section =
        page.topTracksSection
            ?: page.sections.entries
                .firstOrNull { (_, items) ->
                    items.filterIsInstance<SongItem>().any { !it.isVideoSong && !it.isPodcast && it.album != null }
                }?.key
            ?: page.sections.entries
                .firstOrNull { (_, items) ->
                    items.isNotEmpty() && items.all { it is SongItem && !it.isVideoSong && !it.isPodcast }
                }?.key
            ?: return emptyList()
    val loaded =
        page.sectionBrowseIds[section]
            ?.let { (id, params) ->
                id?.let { loadItems(it, params) }
            } ?: page.sections[section].orEmpty()
    val cloud = page.sections[section].orEmpty().filterIsInstance<SongItem>().filter { it.isSoundCloud }
    val songs =
        (loaded.filterIsInstance<SongItem>() + cloud)
            .filterNot { it.isVideoSong || it.isPodcast }
            .distinctBy { it.id }
    return BlockedContent.filterSongs(songs)
}
