package io.github.shizum4.hikarimusic.shared.db

fun interface OfflineSongAvailability {
    suspend fun songIds(): Set<String>
}
