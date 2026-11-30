/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.shared.storage

import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.settings.Settings
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.receiveAsFlow

/**
 * What an explicit user download or release did to the active profile's library, for the
 * download-first core on the platform side: songs it now wants on disk, a playlist it just saved
 * to download, and songs it let go of. Only an explicit action emits here, never a sync, a like or
 * a flow that shrank, so a profile switch, a page refresh or a hub merge never deletes files.
 */
object LibraryHolds {
    sealed interface Action {
        data class Download(val songs: List<SongItem>) : Action
        data class DownloadPlaylist(val id: String) : Action
        data class Release(val ids: List<String>) : Action
    }

    data class Change(val profileId: String, val action: Action)

    private val changes = Channel<Change>(Channel.UNLIMITED)
    val events = changes.receiveAsFlow()

    fun want(songs: List<SongItem>) {
        if (songs.isNotEmpty()) emit(Action.Download(songs))
    }

    fun wantPlaylist(id: String) = emit(Action.DownloadPlaylist(id))

    fun release(songIds: Collection<String>) {
        if (songIds.isNotEmpty()) emit(Action.Release(songIds.distinct()))
    }

    private fun emit(action: Action) {
        val profileId = Settings.shared.currentProfileId
        if (profileId.isNotBlank()) changes.trySend(Change(profileId, action))
    }
}
