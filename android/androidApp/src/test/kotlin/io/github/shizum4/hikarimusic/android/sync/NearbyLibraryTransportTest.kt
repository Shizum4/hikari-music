package io.github.shizum4.hikarimusic.android.sync

import java.net.ServerSocket
import javax.crypto.AEADBadTagException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import javax.crypto.Cipher
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class NearbyLibraryTransportTest {
    @Test
    fun bothDevicesReceiveTheSameMergedLibraryOverTcp() = runBlocking {
        val key = ByteArray(32) { it.toByte() }
        val port = ServerSocket(0).use { it.localPort }
        val song = buildJsonObject { put("phone-like", true) }
        val playlist = buildJsonObject { put("quest-playlist", true) }
        var received = playlist
        var exchanges = 0
        val listener = launch {
            NearbyLibraryTransport.run(key, "", { received }, { incoming ->
                exchanges++
                kotlinx.serialization.json.JsonObject(received + incoming).also { received = it }
            }, port)
        }
        try {
            val answer = withContext(Dispatchers.IO) {
                withTimeout(5_000) {
                    var result: kotlinx.serialization.json.JsonObject? = null
                    while (result == null) {
                        result = try {
                            NearbyLibraryTransport.exchange(key, "127.0.0.1", song, port)
                        } catch (_: java.net.ConnectException) {
                            delay(20)
                            null
                        }
                    }
                    result
                }
            }
            val expected = kotlinx.serialization.json.JsonObject(song + playlist)
            assertEquals(expected, answer)
            val repeated = withContext(Dispatchers.IO) {
                NearbyLibraryTransport.exchange(key, "127.0.0.1", expected, port)
            }
            assertEquals(expected, repeated)
            listener.cancelAndJoin()
            assertEquals(1, exchanges)
            assertEquals(expected, received)
        } finally {
            listener.cancelAndJoin()
        }
    }

    @Test
    fun desktopFixtureAuthenticatesOnlyInItsOriginalDirection() {
        val key = ByteArray(32) { it.toByte() }
        val challenge = ByteArray(32) { (it + 32).toByte() }
        val nonce = ByteArray(12) { (it + 64).toByte() }
        val frame = intArrayOf(153, 155, 216, 1, 28, 13, 250, 20, 229, 23, 74, 229, 196, 24, 54, 247, 176, 233, 173, 236, 182, 5, 113).map(Int::toByte).toByteArray()
        val request = NearbyLibraryTransport.cipher(Cipher.DECRYPT_MODE, key, challenge, 1, nonce)
        assertArrayEquals("""{"v":1}""".encodeToByteArray(), request.doFinal(frame))
        val response = NearbyLibraryTransport.cipher(Cipher.DECRYPT_MODE, key, challenge, 2, nonce)
        assertThrows(AEADBadTagException::class.java) { response.doFinal(frame) }
    }
}
