/**
 * Dedicated WebSocket HTTP client for DeviceConnect (with the WebSockets plugin
 * installed). Mirrors the existing [io.github.shizum4.hikarimusic.shared.network.createHttpClient].
 */

package io.github.shizum4.hikarimusic.shared.deviceconnect

import io.ktor.client.HttpClient

expect fun createDeviceConnectHttpClient(): HttpClient
