// IncomingLinks.kt

package com.mochyy.mochymusic.importer

import android.content.Context
import com.mochyy.mochymusic.module.catalog.SongItem
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext

/** what happens to a Spotify link opened in Hikari Music */
object IncomingLinks {
    private const val MaxTracks = 60
    private const val AtOnce = 6

    /**
     * The YouTube Music songs for what a Spotify link points at, in the link's order. When Spotify is linked
     * the player itself picks the Spotify version of each song, so this only has to find the songs.
     */
    suspend fun spotifySongs(context: Context, link: String): List<SongItem> = withContext(Dispatchers.IO) {
        val parsed = LinkImporter.fetch(link)
        val tracks = (parsed.likedSongs + parsed.playlists.values.flatten())
            .distinctBy { it.sourceId ?: "${it.title}|${it.artist}" }
            .take(MaxTracks)
        if (tracks.isEmpty()) throw LinkImportException("There is nothing in that Spotify link to play.")
        val matcher = TrackMatcher(ImportMatches.get(context), ImportSource.SPOTIFY)
        val gate = Semaphore(AtOnce)
        val found = coroutineScope {
            tracks.map { track -> async { gate.withPermit { runCatching { matcher.match(track) }.getOrNull() } } }.awaitAll()
        }
        matcher.flush()
        found.filterNotNull()
    }
}
