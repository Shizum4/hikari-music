/**
 * Resolve the device's own LAN IPv4 address (used to advertise the local server).
 */

package io.github.shizum4.hikarimusic.shared.deviceconnect

internal expect fun getLocalIpV4Addresses(): List<String>

fun getLocalIpV4Address(): String? = getLocalIpV4Addresses().firstOrNull()
