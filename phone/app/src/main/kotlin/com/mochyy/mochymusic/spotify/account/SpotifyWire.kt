// the wire layer of the native Spotify sign-in: protobuf reading, the hashcash puzzle and the http calls, after the way Melo (github.com/aarush-io/melo, GPL-3.0) talks to Spotify

package com.mochyy.mochymusic.spotify.account

import android.os.Build
import android.os.SystemClock
import com.google.protobuf.CodedInputStream
import com.google.protobuf.CodedOutputStream
import com.google.protobuf.WireFormat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.selects.select
import kotlinx.coroutines.suspendCancellableCoroutine
import okhttp3.Call
import okhttp3.Callback
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.nio.ByteBuffer
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/** the android app's own identity, the numbers its network messages carry; they are no developer registration */
internal object SpotifyAndroid {
    const val CLIENT_ID = "9a8d2f0ce77a4e248bb71fefcb557637"
    const val VERSION = "9.2.0.26"

    val userAgent: String
        get() = "Spotify/$VERSION Android/${Build.VERSION.SDK_INT} (${Build.MODEL})"
}

internal open class SpotifyFailure(message: String, val status: Int? = null) : IOException(message)

internal class SpotifyAuthRequired(message: String) : SpotifyFailure(message, 401)

internal class SpotifyRateLimited(message: String, val waitMs: Long) : SpotifyFailure(message, 429)

internal fun proto(write: CodedOutputStream.() -> Unit): ByteArray {
    val buffer = ByteArrayOutputStream()
    CodedOutputStream.newInstance(buffer).apply {
        write()
        flush()
    }
    return buffer.toByteArray()
}

/** one protobuf message read without a schema, fields asked for by number */
internal class Proto(bytes: ByteArray) {
    private val data = mutableMapOf<Int, MutableList<ByteArray>>()
    private val numbers = mutableMapOf<Int, Int>()
    private val longs = mutableMapOf<Int, Long>()

    init {
        val input = CodedInputStream.newInstance(bytes)
        while (!input.isAtEnd) {
            val tag = input.readTag()
            val field = WireFormat.getTagFieldNumber(tag)
            when (WireFormat.getTagWireType(tag)) {
                WireFormat.WIRETYPE_LENGTH_DELIMITED -> data.getOrPut(field, ::mutableListOf).add(input.readByteArray())
                WireFormat.WIRETYPE_VARINT -> input.readInt64().let { longs[field] = it; numbers[field] = it.toInt() }
                else -> if (!input.skipField(tag)) error("Invalid Protobuf response.")
            }
        }
    }

    fun bytes(field: Int): ByteArray? = data[field]?.lastOrNull()
    fun text(field: Int): String? = bytes(field)?.decodeToString()
    fun number(field: Int): Int? = numbers[field]
    fun message(field: Int): Proto? = bytes(field)?.let(::Proto)
    fun messages(field: Int): List<Proto> = data[field].orEmpty().map(::Proto)
    fun texts(field: Int): List<String> = data[field].orEmpty().map { it.decodeToString() }
}

/** the proof of work Spotify asks for before it hands out a token */
internal suspend fun solveHashcash(context: ByteArray, prefix: ByteArray, bits: Int): ByteArray = coroutineScope {
    if (bits !in 0..64 || prefix.size !in 1..256) throw SpotifyFailure("Invalid Hashcash challenge.")
    val started = System.nanoTime()
    val seed = ByteBuffer.wrap(MessageDigest.getInstance("SHA-1").digest(context)).getLong(12)
    val count = Runtime.getRuntime().availableProcessors().coerceIn(1, 4)
    val workers = List(count) { worker ->
        async(Dispatchers.Default) {
            val digest = MessageDigest.getInstance("SHA-1")
            val input = prefix.copyOf(prefix.size + 16)
            val candidate = ByteBuffer.wrap(input)
            val hash = ByteArray(20)
            val result = ByteBuffer.wrap(hash)
            var counter = worker.toLong()
            var iterations = 0
            while (true) {
                if (iterations++ and 1023 == 0) {
                    ensureActive()
                    if (System.nanoTime() - started >= 30_000_000_000L) {
                        throw SpotifyFailure("Solving the Spotify challenge is taking too long. Try signing in again.")
                    }
                }
                candidate.putLong(prefix.size, seed + counter).putLong(prefix.size + 8, counter)
                digest.update(input)
                digest.digest(hash, 0, hash.size)
                if (java.lang.Long.numberOfTrailingZeros(result.getLong(12)) >= bits) {
                    return@async input.copyOfRange(prefix.size, input.size)
                }
                counter += count
            }
            @Suppress("UNREACHABLE_CODE")
            error("Unreachable")
        }
    }
    try {
        select { workers.forEach { worker -> worker.onAwait { it } } }
    } finally {
        workers.forEach { it.cancel() }
    }
}

internal object SpotifyTransport {
    private val client = OkHttpClient.Builder()
        .addInterceptor { chain ->
            chain.proceed(chain.request().newBuilder().header("User-Agent", SpotifyAndroid.userAgent).build())
        }
        .followRedirects(false)
        .followSslRedirects(false)
        .retryOnConnectionFailure(true)
        .connectTimeout(8, TimeUnit.SECONDS)
        .callTimeout(25, TimeUnit.SECONDS)
        .build()

    // per host, the moment before which Spotify asked not to be called again
    private val limitedUntil = ConcurrentHashMap<String, Long>()

    suspend fun send(request: Request, operation: String): ByteArray {
        val host = request.url.host
        var limited = 0
        while (true) {
            val wait = (limitedUntil[host] ?: 0) - SystemClock.elapsedRealtime()
            if (wait > 0) delay(minOf(wait, MAX_WAIT_MS))
            try {
                return sendOnce(request, operation)
            } catch (failure: SpotifyRateLimited) {
                limitedUntil.merge(host, SystemClock.elapsedRealtime() + failure.waitMs, ::maxOf)
                if (++limited > MAX_RETRIES) throw failure
            }
        }
    }

    private suspend fun sendOnce(request: Request, operation: String): ByteArray = suspendCancellableCoroutine { continuation ->
        val call = client.newCall(request)
        continuation.invokeOnCancellation { call.cancel() }
        call.enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) {
                continuation.resumeWithException(SpotifyFailure("$operation: connection unavailable."))
            }

            override fun onResponse(call: Call, response: Response) {
                response.use {
                    try {
                        if (response.code == 429) {
                            val seconds = response.header("Retry-After")?.trim()?.toLongOrNull()
                            throw SpotifyRateLimited(
                                "$operation: Spotify is limiting requests. Try again in a minute.",
                                (seconds ?: 5L).coerceIn(1, 120) * 1000,
                            )
                        }
                        if (!response.isSuccessful) throw SpotifyFailure("$operation: HTTP response ${response.code}.", response.code)
                        val body = response.body ?: throw SpotifyFailure("$operation: empty response.")
                        val source = body.source()
                        if (source.request(MAX_RESPONSE_BYTES + 1)) throw SpotifyFailure("$operation: response too large.")
                        continuation.resume(source.readByteArray())
                    } catch (failure: IOException) {
                        continuation.resumeWithException(failure)
                    }
                }
            }
        })
    }

    private const val MAX_RESPONSE_BYTES = 8L * 1024 * 1024
    private const val MAX_WAIT_MS = 15_000L
    private const val MAX_RETRIES = 2
}
