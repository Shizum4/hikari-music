// a signed-in Spotify account read through the app protocols, for importing playlists and liked songs

package com.mochyy.mochymusic.importer.account

import com.mochyy.mochymusic.importer.ImportedTrack
import com.mochyy.mochymusic.spotify.account.SpotifyAuthRequired
import com.mochyy.mochymusic.spotify.account.SpotifyCatalogClient
import com.mochyy.mochymusic.spotify.account.SpotifySessionHandle
import com.mochyy.mochymusic.spotify.account.SpotifyTrack
import java.io.IOException

internal class NativeSpotifyLibrary(handle: SpotifySessionHandle) : AccountLibrary {
    private val session = handle.session
    private val client = SpotifyCatalogClient(session)
    private var liked: List<Pair<String, Long>>? = null

    override val accountName: String? = null

    override suspend fun playlists(): List<RemotePlaylist> = guarded {
        val saved = client.savedTrackUris().also { liked = it }
        val result = mutableListOf(RemotePlaylist(LIKED_ID, "Liked Songs", saved.size, isLiked = true))
        client.playlists().forEach { playlist ->
            result += RemotePlaylist(
                id = playlist.uri,
                name = playlist.name,
                trackCount = playlist.trackCount,
                subtitle = playlist.owner?.takeIf { it.isNotBlank() }?.let { "by $it" },
                coverUrl = playlist.imageUrl,
            )
        }
        result
    }

    override suspend fun tracks(playlist: RemotePlaylist): List<ImportedTrack> = guarded {
        if (playlist.isLiked) {
            val saved = liked ?: client.savedTrackUris().also { liked = it }
            val added = saved.toMap()
            client.hydrate(saved.map { it.first }).map { it.toImported(added[it.uri]) }
        } else {
            client.playlistTracks(playlist.id).map { it.toImported(null) }
        }
    }

    private fun SpotifyTrack.toImported(addedAt: Long?) = ImportedTrack(
        title = title,
        artist = artist,
        album = album,
        durationMs = durationMs.takeIf { it > 0 },
        thumbnailUrl = imageUrl,
        addedAtMs = addedAt,
        sourceId = uri,
        isrc = isrc,
    )

    private suspend fun <T> guarded(block: suspend () -> T): T = try {
        block()
    } catch (e: SpotifyAuthRequired) {
        throw AccountImportException("Spotify needs you to sign in again.", signedOut = true)
    } catch (e: IOException) {
        throw AccountImportException(e.message ?: "Couldn't read your Spotify library.")
    }

    private companion object {
        const val LIKED_ID = "spotify:liked"
    }
}
