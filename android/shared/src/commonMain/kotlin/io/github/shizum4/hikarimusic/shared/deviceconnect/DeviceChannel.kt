
package io.github.shizum4.hikarimusic.shared.deviceconnect

import kotlinx.coroutines.flow.Flow

interface DeviceChannel {
    val remoteHost: String?

    val incoming: Flow<String>

    suspend fun send(text: String)

    suspend fun close()
}
