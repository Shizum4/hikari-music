/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.shared.soundcloud

import io.github.shizum4.hikarimusic.shared.model.AlbumItem
import io.github.shizum4.hikarimusic.shared.model.ArtistItem
import io.github.shizum4.hikarimusic.shared.model.SearchSummary
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.model.YTItem
import kotlin.math.abs

private val BRACKETS = Regex("""[(\[][^)\]]*[)\]]""")
private val FEATURING = Regex("""\s(feat\.?|ft\.?|featuring)\s.*$""")
private val NOT_WORD = Regex("""[^\p{L}\p{N}]+""")

/** Title or artist reduced to its words: case, brackets ("(Official Video)"), "feat. …" and punctuation removed. */
internal fun searchKey(text: String): String =
    text
        .lowercase()
        .replace(BRACKETS, " ")
        .replace(FEATURING, "")
        .replace(NOT_WORD, "")

/** The same recording: equal title words, one artist name inside the other, lengths within 3 s when both are known. */
internal fun sameRecording(
    a: SongItem,
    b: SongItem,
): Boolean {
    if (searchKey(a.title) != searchKey(b.title)) return false
    val artistA = searchKey(a.artists.firstOrNull()?.name.orEmpty())
    val artistB = searchKey(b.artists.firstOrNull()?.name.orEmpty())
    if (artistA.isEmpty() || artistB.isEmpty() || (artistA !in artistB && artistB !in artistA)) return false
    val lengthA = a.duration ?: return true
    val lengthB = b.duration ?: return true
    return abs(lengthA - lengthB) <= 3
}

/**
 * One result list for both sources: a SoundCloud track that YouTube already has is dropped (YouTube
 * streams are the better known quality and SoundCloud previews never get here), the rest join the
 * songs shelf. [fallbackTitle] names a shelf only when YouTube returned no songs at all.
 */
fun mergeSoundCloudResults(
    summaries: List<SearchSummary>,
    soundCloud: List<SongItem>,
    fallbackTitle: String,
    collections: List<YTItem> = emptyList(),
): List<SearchSummary> = mergeSongs(mergeCollections(summaries, collections), soundCloud, fallbackTitle)

/**
 * SoundCloud artists and albums join YouTube's Artists and Albums shelves, minus names YouTube
 * already lists (albums also compare the first artist).
 */
internal fun mergeCollections(
    summaries: List<SearchSummary>,
    collections: List<YTItem>,
): List<SearchSummary> {
    if (collections.isEmpty()) return summaries
    fun ArtistItem.key() = searchKey(title)

    fun AlbumItem.key() = searchKey(title) + "|" + searchKey(artists.firstOrNull()?.name.orEmpty())
    val artists = collections.filterIsInstance<ArtistItem>()
    val albums = collections.filterIsInstance<AlbumItem>()
    var artistsPlaced = false
    var albumsPlaced = false
    val merged = summaries.map { summary ->
        if (summary.isTopResult || summary.items.isEmpty()) return@map summary
        when {
            summary.items.all { it is ArtistItem } -> {
                artistsPlaced = true
                val known = summary.items.mapTo(hashSetOf()) { (it as ArtistItem).key() }
                summary.copy(items = summary.items + artists.filter { known.add(it.key()) })
            }
            summary.items.all { it is AlbumItem } -> {
                albumsPlaced = true
                val known = summary.items.mapTo(hashSetOf()) { (it as AlbumItem).key() }
                summary.copy(items = summary.items + albums.filter { known.add(it.key()) })
            }
            else -> summary
        }
    }
    return merged + listOfNotNull(
        artists.takeIf { !artistsPlaced && it.isNotEmpty() }?.let { SearchSummary("Artists", it.distinctBy { artist -> artist.key() }) },
        albums.takeIf { !albumsPlaced && it.isNotEmpty() }?.let { SearchSummary("Albums", it.distinctBy { album -> album.key() }) },
    )
}

private fun mergeSongs(
    summaries: List<SearchSummary>,
    soundCloud: List<SongItem>,
    fallbackTitle: String,
): List<SearchSummary> {
    if (soundCloud.isEmpty()) return summaries
    val youTubeSongs = summaries.flatMap { it.items }.filterIsInstance<SongItem>()
    val fresh =
        soundCloud
            .filter { track -> youTubeSongs.none { !it.isUnavailable && sameRecording(it, track) } }
            .fold(emptyList<SongItem>()) { kept, track -> if (kept.any { sameRecording(it, track) }) kept else kept + track }
    if (fresh.isEmpty()) return summaries
    val songsShelf = summaries.indexOfFirst { !it.isTopResult && it.items.isNotEmpty() && it.items.all { item -> item is SongItem } }
    val shelves = if (songsShelf < 0) summaries + SearchSummary(fallbackTitle, fresh) else summaries
    return shelves.mapIndexed { index, summary ->
        val items = if (index == songsShelf) blendSearchItems(summary.items, fresh) else summary.items
        summary.copy(items = items.filterNot { item -> item is SongItem && item.isUnavailable && fresh.any { sameRecording(item, it) } })
    }.filter { it.items.isNotEmpty() }
}

private fun blendSearchItems(primary: List<YTItem>, extra: List<YTItem>): List<YTItem> = buildList {
    primary.chunked(2).forEachIndexed { index, pair ->
        addAll(pair)
        extra.getOrNull(index)?.let(::add)
    }
    addAll(extra.drop((primary.size + 1) / 2))
}
