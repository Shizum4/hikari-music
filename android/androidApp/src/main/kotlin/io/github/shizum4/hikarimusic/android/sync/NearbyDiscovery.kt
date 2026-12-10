package io.github.shizum4.hikarimusic.android.sync

import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.NetworkInterface
import java.net.SocketTimeoutException
import java.security.MessageDigest
import java.security.SecureRandom
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec
import kotlinx.coroutines.isActive
import kotlin.coroutines.coroutineContext

internal class NearbyDiscovery(private val port: Int, private val domain: String) {
    suspend fun answer(key: ByteArray) {
        DatagramSocket(port).use { socket ->
            socket.soTimeout = 1_000
            while (coroutineContext.isActive) {
                val packet = DatagramPacket(ByteArray(65), 65)
                try {
                    socket.receive(packet)
                } catch (_: SocketTimeoutException) {
                    continue
                }
                if (packet.length != 64) continue
                val challenge = packet.data.copyOfRange(0, 32)
                if (!MessageDigest.isEqual(tag(key, "/probe", challenge), packet.data.copyOfRange(32, 64))) continue
                val response = tag(key, "/reply", challenge)
                socket.send(DatagramPacket(response, response.size, packet.address, packet.port))
            }
        }
    }

    fun find(key: ByteArray): Set<String> = DatagramSocket().use { socket ->
        val interfaces = NetworkInterface.getNetworkInterfaces()?.toList().orEmpty().filter { it.isUp && !it.isLoopback }
        val local = interfaces.flatMap { it.inetAddresses.toList() }.toSet()
        val destinations = interfaces.flatMap { it.interfaceAddresses.mapNotNull { address -> address.broadcast } }.toSet()
        val challenge = ByteArray(32).also(SecureRandom()::nextBytes)
        val probe = challenge + tag(key, "/probe", challenge)
        val expected = tag(key, "/reply", challenge)
        socket.broadcast = true
        for (destination in destinations.ifEmpty { setOf(InetAddress.getByName("255.255.255.255")) }) {
            runCatching { socket.send(DatagramPacket(probe, probe.size, InetSocketAddress(destination, port))) }
        }
        val peers = linkedSetOf<String>()
        val until = System.nanoTime() + 350_000_000
        while (peers.size < 16) {
            val remaining = ((until - System.nanoTime()) / 1_000_000).toInt()
            if (remaining <= 0) break
            socket.soTimeout = remaining
            val packet = DatagramPacket(ByteArray(33), 33)
            try {
                socket.receive(packet)
            } catch (_: SocketTimeoutException) {
                break
            }
            if (packet.length == 32 && packet.address !in local && !packet.address.isLoopbackAddress &&
                MessageDigest.isEqual(expected, packet.data.copyOf(32))
            ) {
                packet.address.hostAddress?.let(peers::add)
            }
        }
        peers
    }

    private fun tag(key: ByteArray, label: String, challenge: ByteArray): ByteArray =
        Mac.getInstance("HmacSHA256").run {
            init(SecretKeySpec(key, "HmacSHA256"))
            update(domain.encodeToByteArray())
            update(label.encodeToByteArray())
            doFinal(challenge)
        }
}
