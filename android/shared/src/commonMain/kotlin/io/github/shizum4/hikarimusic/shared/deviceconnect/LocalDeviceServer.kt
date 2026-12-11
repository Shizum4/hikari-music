
package io.github.shizum4.hikarimusic.shared.deviceconnect

expect class LocalDeviceServer() {
    fun start(
        port: Int,
        onFailure: (Throwable) -> Unit,
        onChannel: suspend (DeviceChannel) -> Unit,
    ): Int

    fun stop()
}
