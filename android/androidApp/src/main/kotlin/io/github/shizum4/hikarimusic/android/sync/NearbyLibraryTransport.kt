package io.github.shizum4.hikarimusic.android.sync

import java.io.DataInputStream
import java.io.DataOutputStream
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketTimeoutException
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.jsonObject
import timber.log.Timber

internal object NearbyLibraryTransport {
    private const val PORT = 18797
    private const val MAX_BYTES = 8 * 1024 * 1024
    private val random = SecureRandom()

    fun createCode(): String = Base64.getUrlEncoder().withoutPadding().encodeToString(randomBytes(32))

    fun decodeCode(code: String): ByteArray? = try {
        Base64.getUrlDecoder().decode(code).takeIf { it.size == 32 }
    } catch (_: IllegalArgumentException) {
        null
    }

    suspend fun run(
        key: ByteArray,
        addresses: String,
        snapshot: suspend () -> JsonObject?,
        merge: suspend (JsonObject) -> JsonObject?,
        port: Int = PORT,
    ): Unit = withContext(Dispatchers.IO) {
        val discovery = NearbyDiscovery(port, "hikari-music-library-v1")
        coroutineScope {
            launch {
                while (isActive) {
                    try {
                        listen(key, snapshot, merge, port)
                    } catch (e: CancellationException) {
                        throw e
                    } catch (e: Exception) {
                        Timber.tag("NearbySync").w(e, "Could not listen for peers")
                        delay(2_000)
                    }
                }
            }
            launch {
                try {
                    discovery.answer(key)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Timber.tag("NearbySync").d(e, "Nearby discovery could not start")
                }
            }
            val configured = addresses.split(',').map(String::trim).filter(String::isNotEmpty).distinct().take(16)
            while (isActive) {
                val hosts = configured + runCatching { discovery.find(key) }.getOrDefault(emptySet())
                for (host in hosts.distinct().take(16)) {
                    try {
                        val local = snapshot() ?: continue
                        merge(exchange(key, host, local, port))
                    } catch (e: CancellationException) {
                        throw e
                    } catch (e: Exception) {
                        Timber.tag("NearbySync").d(e, "Peer exchange did not finish")
                    }
                }
                delay(5_000)
            }
        }
    }

    internal fun exchange(key: ByteArray, host: String, local: JsonObject, port: Int): JsonObject =
        Socket().use { socket ->
            socket.connect(InetSocketAddress(host, port), 1_500)
            socket.soTimeout = 5_000
            val challenge = ByteArray(32).also(DataInputStream(socket.getInputStream())::readFully)
            send(socket, key, challenge, 3, buildJsonObject { put("revision", revision(local)) })
            if (receive(socket, key, challenge, 4, limit = 128)["unchanged"] == JsonPrimitive(true)) return@use local
            send(socket, key, challenge, 1, local)
            receive(socket, key, challenge, 2)
        }

    private suspend fun listen(
        key: ByteArray,
        snapshot: suspend () -> JsonObject?,
        merge: suspend (JsonObject) -> JsonObject?,
        port: Int,
    ) {
        ServerSocket().use { listener ->
            listener.reuseAddress = true
            listener.bind(InetSocketAddress(port))
            listener.soTimeout = 1_000
            while (kotlin.coroutines.coroutineContext.isActive) {
                val connection = try {
                    listener.accept()
                } catch (_: SocketTimeoutException) {
                    continue
                }
                try {
                    connection.use { socket ->
                        socket.soTimeout = 2_000
                        val challenge = randomBytes(32)
                        DataOutputStream(socket.getOutputStream()).write(challenge)
                        val request = receive(socket, key, challenge, 3, limit = 128)
                        val local = snapshot() ?: return@use
                        val unchanged = request["revision"] == JsonPrimitive(revision(local))
                        send(socket, key, challenge, 4, buildJsonObject { put("unchanged", unchanged) })
                        if (unchanged) return@use
                        val merged = merge(receive(socket, key, challenge, 1)) ?: return@use
                        send(socket, key, challenge, 2, merged)
                    }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Timber.tag("NearbySync").d(e, "Incoming peer exchange did not finish")
                }
            }
        }
    }

    private fun send(socket: Socket, key: ByteArray, challenge: ByteArray, direction: Byte, doc: JsonObject) {
        val plaintext = doc.toString().encodeToByteArray()
        require(plaintext.size <= MAX_BYTES)
        val nonce = randomBytes(12)
        val sealed = cipher(Cipher.ENCRYPT_MODE, key, challenge, direction, nonce).doFinal(plaintext)
        DataOutputStream(socket.getOutputStream()).apply {
            writeInt(sealed.size)
            write(nonce)
            write(sealed)
            flush()
        }
    }

    private fun receive(
        socket: Socket,
        key: ByteArray,
        challenge: ByteArray,
        direction: Byte,
        limit: Int = MAX_BYTES,
    ): JsonObject {
        val input = DataInputStream(socket.getInputStream())
        val size = input.readInt()
        require(size in 16..limit + 16)
        val nonce = ByteArray(12).also(input::readFully)
        val sealed = ByteArray(size).also(input::readFully)
        val plaintext = cipher(Cipher.DECRYPT_MODE, key, challenge, direction, nonce).doFinal(sealed)
        return Json.parseToJsonElement(plaintext.decodeToString(throwOnInvalidSequence = true)).jsonObject
    }

    private fun revision(doc: JsonObject): String {
        val canonical = SyncMerge.canonical(JsonObject(doc - "profile"))
        return MessageDigest.getInstance("SHA-256").digest(canonical.encodeToByteArray())
            .joinToString("") { "%02x".format(it) }
    }

    private fun randomBytes(size: Int) = ByteArray(size).also(random::nextBytes)

    internal fun cipher(mode: Int, key: ByteArray, challenge: ByteArray, direction: Byte, nonce: ByteArray): Cipher =
        Cipher.getInstance("AES/GCM/NoPadding").apply {
            init(mode, SecretKeySpec(key, "AES"), GCMParameterSpec(128, nonce))
            updateAAD("hikari-music-library-v1".encodeToByteArray())
            updateAAD(challenge)
            updateAAD(byteArrayOf(direction))
        }
}
