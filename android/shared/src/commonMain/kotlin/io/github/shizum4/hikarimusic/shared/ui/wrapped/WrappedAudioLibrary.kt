package io.github.shizum4.hikarimusic.shared.ui.wrapped

import io.github.shizum4.hikarimusic.shared.model.SongItem

internal interface WrappedAudioLibrary {
    suspend fun prepare(song: SongItem): String

    fun activate() {}

    fun close()
}

internal expect fun createWrappedAudioLibrary(onInterrupted: () -> Unit): WrappedAudioLibrary

internal const val WRAPPED_AUDIO_FILE_LIMIT = 32L * 1024 * 1024
internal const val WRAPPED_AUDIO_RESERVE = 16L * 1024 * 1024
