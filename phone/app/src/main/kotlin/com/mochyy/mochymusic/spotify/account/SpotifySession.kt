// signing in to Spotify the way its own Android app does (email code or password through Login5), and keeping the session, after Melo (github.com/aarush-io/melo, GPL-3.0)

package com.mochyy.mochymusic.spotify.account

import android.content.Context
import android.media.AudioManager
import android.os.Build
import android.os.SystemClock
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.core.content.edit
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONObject
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

internal class StoredCredential(val username: String, val bytes: ByteArray)

internal class LoginGrant(val access: String, val expiresAt: Long, val credential: StoredCredential?) {
    fun valid() = SystemClock.elapsedRealtime() < expiresAt
}

private class Login5Refused(message: String) : SpotifyFailure(message)

private const val PROTOBUF = "application/x-protobuf"

private class Login5(private val transport: SpotifyTransport, private val clientId: String, private val deviceId: String) {
    suspend fun email(clientToken: String, email: String, flowId: String, code: suspend (Int) -> String): LoginGrant =
        exchange(clientToken, 111, proto { writeString(1, email) }, version = 4, flowId = flowId, requestCode = code)

    suspend fun password(clientToken: String, username: String, password: String, code: suspend (Int) -> String): LoginGrant {
        val credential = proto {
            writeString(1, username)
            writeString(2, password)
        }
        try {
            return try {
                exchange(clientToken, 101, credential, version = 4, flowId = UUID.randomUUID().toString(), requestCode = code)
            } catch (failure: Login5Refused) {
                exchange(clientToken, 101, credential, requestCode = code)
            }
        } finally {
            credential.fill(0)
        }
    }

    suspend fun restore(clientToken: String, saved: StoredCredential): LoginGrant =
        exchange(clientToken, 100, proto {
            writeString(1, saved.username)
            writeByteArray(2, saved.bytes)
        }) { throw SpotifyAuthRequired("Spotify needs you to sign in again.") }

    private suspend fun exchange(
        clientToken: String,
        method: Int,
        credentials: ByteArray,
        version: Int = 3,
        flowId: String? = null,
        requestCode: suspend (Int) -> String,
    ): LoginGrant {
        var context: ByteArray? = null
        var solutions = emptyList<ByteArray>()
        var codeSubmitted = false
        repeat(4) {
            val body = proto {
                writeByteArray(1, proto {
                    writeString(1, clientId)
                    writeString(2, deviceId)
                })
                context?.let { writeByteArray(2, it) }
                if (solutions.isNotEmpty()) writeByteArray(3, proto { solutions.forEach { writeByteArray(1, it) } })
                if (version == 4 && flowId != null) writeString(6, flowId)
                writeByteArray(method, credentials)
            }
            val request = Request.Builder().url("https://login5.spotify.com/v$version/login")
                .header("Accept", PROTOBUF)
                .header("client-token", clientToken)
                .post(body.toRequestBody(PROTOBUF.toMediaType()))
                .build()
            val response = try {
                Proto(transport.send(request, "Spotify sign-in"))
            } catch (failure: SpotifyFailure) {
                if (failure.status == 400) throw Login5Refused("Spotify rejected the sign-in protocol v$version.")
                throw failure
            } finally {
                body.fill(0)
            }
            response.message(1)?.let(::readGrant)?.let { return it }
            response.number(2)?.let { error ->
                throw when (error) {
                    1 -> SpotifyFailure(
                        when {
                            method == 111 && codeSubmitted -> "Spotify rejected the code. Start again."
                            method == 111 -> "Spotify rejected that email."
                            else -> "Spotify rejected the sign-in details."
                        },
                        401,
                    )
                    3 -> Login5Refused("Spotify rejected the sign-in protocol v$version.")
                    5 -> SpotifyFailure("Spotify doesn't know this account.", 401)
                    6, 8 -> SpotifyFailure("Spotify asks to try again later.", 429)
                    else -> SpotifyFailure("Spotify sign-in rejected (code $error).")
                }
            }

            val challengeContext = response.bytes(5) ?: throw SpotifyFailure("Missing Login5 context.")
            val challenges = response.message(3)?.messages(1).orEmpty()
            if (challenges.isEmpty() || challenges.size > 4) throw SpotifyFailure("Unexpected Login5 challenge.")
            context = challengeContext
            solutions = challenges.map { challenge ->
                val hashcash = challenge.message(1)
                if (hashcash != null) {
                    val prefix = hashcash.bytes(1) ?: throw SpotifyFailure("Invalid Hashcash challenge.")
                    val start = System.nanoTime()
                    val suffix = solveHashcash(challengeContext, prefix, hashcash.number(2) ?: 0)
                    val elapsed = System.nanoTime() - start
                    proto {
                        writeByteArray(1, proto {
                            writeByteArray(1, suffix)
                            writeByteArray(2, proto {
                                writeInt64(1, elapsed / 1_000_000_000L)
                                writeInt32(2, (elapsed % 1_000_000_000L).toInt())
                            })
                        })
                    }
                } else {
                    val codeChallenge = challenge.message(2) ?: throw SpotifyFailure(
                        if (method == 101) "Spotify asks for a check that needs the email code. Sign in with the code instead."
                        else "Spotify asks for a check this app can't show yet.",
                    )
                    val length = codeChallenge.number(2)?.takeIf { it in 1..12 } ?: 6
                    val value = requestCode(length)
                    codeSubmitted = true
                    proto { writeByteArray(2, proto { writeString(1, value) }) }
                }
            }
        }
        throw SpotifyFailure("Spotify keeps renewing the login challenge.")
    }

    private fun readGrant(ok: Proto): LoginGrant {
        val access = ok.text(2)?.takeIf { it.isNotBlank() && it.all { char -> char in '!'..'~' } }
            ?: throw SpotifyFailure("Invalid Login5 token.")
        val expiry = ok.number(4)?.takeIf { it > 0 } ?: throw SpotifyFailure("Invalid Login5 token lifetime.")
        val username = ok.text(1)?.takeIf(String::isNotBlank)
        val saved = ok.bytes(3)?.takeIf(ByteArray::isNotEmpty)?.let { bytes -> username?.let { StoredCredential(it, bytes) } }
        return LoginGrant(access, SystemClock.elapsedRealtime() + expiry * 1000L - minOf(30_000L, expiry * 100L), saved)
    }
}

/** the saved sign-in, sealed with a key that never leaves the phone's keystore */
internal class SessionVault(context: Context) {
    private val prefs = context.getSharedPreferences("spotify_accounts", Context.MODE_PRIVATE)

    fun load(): StoredCredential? = try {
        val blob = prefs.getString("login5", null)
        val key = keyStore().getKey(KEY, null) as? SecretKey
        if (blob == null || key == null) null else {
            val bytes = Base64.decode(blob, Base64.NO_WRAP)
            val clear = Cipher.getInstance(CIPHER).run {
                init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, bytes.copyOfRange(0, IV_SIZE)))
                doFinal(bytes, IV_SIZE, bytes.size - IV_SIZE)
            }
            val json = JSONObject(clear.decodeToString())
            clear.fill(0)
            StoredCredential(json.getString("username"), Base64.decode(json.getString("credential"), Base64.NO_WRAP))
        }
    } catch (_: Exception) {
        null
    }

    fun save(credential: StoredCredential) {
        val key = keyStore().getKey(KEY, null) as? SecretKey ?: KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply {
            init(
                KeyGenParameterSpec.Builder(KEY, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .build(),
            )
        }.generateKey()
        val blob = Cipher.getInstance(CIPHER).run {
            init(Cipher.ENCRYPT_MODE, key)
            val clear = JSONObject().put("username", credential.username)
                .put("credential", Base64.encodeToString(credential.bytes, Base64.NO_WRAP))
                .toString().encodeToByteArray()
            try { iv + doFinal(clear) } finally { clear.fill(0) }
        }
        prefs.edit { putString("login5", Base64.encodeToString(blob, Base64.NO_WRAP)) }
    }

    fun clear() = prefs.edit { remove("login5") }

    private fun keyStore() = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    private companion object {
        const val IV_SIZE = 12
        const val KEY = "hikari-spotify-login5-v1"
        const val CIPHER = "AES/GCM/NoPadding"
    }
}

internal class SpotifySession(
    private val context: Context,
    private val vault: SessionVault,
    private val deviceId: String,
) {
    class Headers(val client: String, val user: String)

    private class ClientGrant(val token: String, val validUntil: Long, val domains: Set<String>) {
        fun valid() = SystemClock.elapsedRealtime() < validUntil
        fun forHost(host: String): String {
            if (domains.isNotEmpty() && domains.none { host == it || host.endsWith(".$it") }) {
                throw SpotifyFailure("The Spotify token doesn't cover $host.")
            }
            return token
        }
    }

    private val lock = Mutex()
    private val login = Login5(SpotifyTransport, SpotifyAndroid.CLIENT_ID, deviceId)
    private var clientGrant: ClientGrant? = null
    private var userGrant: LoginGrant? = null
    private var stored: StoredCredential? = null

    suspend fun connectEmail(email: String, code: suspend (Int) -> String) = lock.withLock {
        val client = client().forHost("login5.spotify.com")
        save(login.email(client, email.trim(), UUID.randomUUID().toString(), code), null)
    }

    suspend fun connect(username: String, password: String, code: suspend (Int) -> String) = lock.withLock {
        val client = client().forHost("login5.spotify.com")
        save(login.password(client, username.trim(), password, code), null)
    }

    /** reopens the saved account with no request, tokens are asked for when a call first needs them */
    fun restore(credential: StoredCredential) {
        stored = credential
    }

    suspend fun username(): String = lock.withLock {
        stored?.username ?: userGrant?.credential?.username ?: throw SpotifyAuthRequired("Sign in to Spotify again.")
    }

    suspend fun headers(host: String, rejected: Headers? = null): Headers = lock.withLock {
        if (rejected != null && userGrant?.access == rejected.user) userGrant = null
        if (rejected != null && clientGrant?.token == rejected.client) clientGrant = null
        val clientToken = client().forHost(host)
        val user = userGrant?.takeIf(LoginGrant::valid)
            ?: save(login.restore(client().forHost("login5.spotify.com"), stored ?: throw SpotifyAuthRequired("Sign in to Spotify again.")), stored)
        Headers(clientToken, user.access)
    }

    private fun save(grant: LoginGrant, previous: StoredCredential?): LoginGrant {
        grant.credential?.let(vault::save)
        stored = grant.credential ?: previous
        userGrant = grant
        return grant
    }

    private suspend fun client(): ClientGrant = clientGrant?.takeIf(ClientGrant::valid) ?: acquireClientToken().also { clientGrant = it }

    private suspend fun acquireClientToken(): ClientGrant {
        val platform = deviceData()
        var request = proto {
            writeEnum(1, 1)
            writeByteArray(2, proto {
                writeString(1, SpotifyAndroid.VERSION)
                writeString(2, SpotifyAndroid.CLIENT_ID)
                writeByteArray(3, proto {
                    writeByteArray(1, proto { writeByteArray(1, platform) })
                    writeString(2, deviceId)
                })
            })
        }
        repeat(3) {
            val response = post(CLIENT_TOKEN, request)
            response.message(2)?.let { grant ->
                val expires = grant.number(2) ?: 0
                val refresh = grant.number(3)?.takeIf { it > 0 } ?: expires
                val domains = grant.messages(4).mapNotNull { it.text(1)?.trimStart('.')?.lowercase() }.filter(String::isNotBlank).toSet()
                val token = grant.text(1)?.takeIf { it.isNotBlank() && it.all { char -> char in '!'..'~' } }
                    ?: throw SpotifyFailure("The server returned an invalid token.")
                val seconds = minOf(expires, refresh)
                if (seconds <= 0) throw SpotifyFailure("Invalid token lifetime.")
                return ClientGrant(token, SystemClock.elapsedRealtime() + seconds * 1000L - minOf(30_000L, seconds * 100L), domains)
            }
            val challenges = response.message(3) ?: throw SpotifyFailure("ClientToken: unknown response.")
            val state = challenges.text(1)?.takeIf(String::isNotBlank) ?: throw SpotifyFailure("ClientToken: missing challenge state.")
            val answers = challenges.messages(2).map { challenge ->
                val hashcash = challenge.message(4)?.takeIf { challenge.number(1) == 3 }
                    ?: throw SpotifyFailure("ClientToken: unsupported challenge.")
                val prefix = hashcash.text(2)?.let(::decodeHex) ?: throw SpotifyFailure("Invalid Hashcash prefix.")
                val answer = solveHashcash(byteArrayOf(), prefix, hashcash.number(1) ?: 0)
                val suffix = answer.joinToString("") { "%02X".format(it) }
                proto {
                    writeEnum(1, 3)
                    writeByteArray(4, proto { writeString(1, suffix) })
                }
            }
            if (answers.isEmpty()) throw SpotifyFailure("ClientToken: empty challenge.")
            request = proto {
                writeEnum(1, 2)
                writeByteArray(3, proto {
                    writeString(1, state)
                    answers.forEach { writeByteArray(2, it) }
                })
            }
        }
        throw SpotifyFailure("ClientToken: the server keeps renewing the challenge.")
    }

    private suspend fun post(url: String, bytes: ByteArray): Proto {
        val request = Request.Builder().url(url).header("Accept", PROTOBUF).post(bytes.toRequestBody(PROTOBUF.toMediaType()))
        return Proto(SpotifyTransport.send(request.build(), "ClientToken"))
    }

    private fun deviceData(): ByteArray {
        val resources = context.resources
        val display = resources.displayMetrics
        val audio = context.getSystemService(AudioManager::class.java)
        return proto {
            writeByteArray(1, proto {
                writeInt32(1, display.widthPixels)
                writeInt32(2, display.heightPixels)
                writeInt32(3, resources.configuration.smallestScreenWidthDp)
                writeInt32(4, display.densityDpi)
                writeInt32(5, android.util.DisplayMetrics.DENSITY_DEVICE_STABLE)
            })
            writeString(2, Build.VERSION.RELEASE)
            writeUInt32(3, Build.VERSION.SDK_INT)
            writeString(4, Build.DEVICE)
            writeString(5, Build.MODEL)
            writeString(6, Build.BRAND)
            writeString(7, Build.MANUFACTURER)
            writeUInt32(8, audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC))
        }
    }

    private companion object {
        const val CLIENT_TOKEN = "https://clienttoken.spotify.com/v1/clienttoken"
    }
}

private fun decodeHex(text: String): ByteArray? {
    if (text.length % 2 != 0 || text.any { it.digitToIntOrNull(16) == null }) return null
    return ByteArray(text.length / 2) { index -> (text[index * 2].digitToInt(16) * 16 + text[index * 2 + 1].digitToInt(16)).toByte() }
}

/** the one signed-in Spotify account of this app, restored from the vault when first asked for */
internal object SpotifyAccounts {
    private val lock = Mutex()
    @Volatile private var active: SpotifySession? = null

    val signedIn: Boolean get() = active != null

    @Volatile private var appContext: Context? = null

    /** called once at start-up: remembers the app and restores a saved account in the background, so search knows at once */
    fun warmUp(context: Context) {
        appContext = context.applicationContext
        Thread {
            kotlinx.coroutines.runBlocking { runCatching { restore(context.applicationContext) } }
        }.start()
    }

    /** the signed-in account, restored from the vault when this run hasn't yet */
    suspend fun session(): SpotifySession? = active ?: appContext?.let { restore(it) }

    fun current(): SpotifySession? = active

    private fun create(context: Context): SpotifySession {
        val app = context.applicationContext
        val prefs = app.getSharedPreferences("spotify_device", Context.MODE_PRIVATE)
        val id = prefs.getString("id", null) ?: UUID.randomUUID().toString().also { value -> prefs.edit { putString("id", value) } }
        return SpotifySession(app, SessionVault(app), id)
    }

    suspend fun restore(context: Context): SpotifySession? = lock.withLock {
        active?.let { return@withLock it }
        val saved = SessionVault(context.applicationContext).load() ?: return@withLock null
        create(context).also { it.restore(saved); active = it }
    }

    /** a fresh session for a sign-in in progress, kept as the account once it succeeds */
    fun begin(context: Context): SpotifySession = create(context)

    fun attach(session: SpotifySession) {
        active = session
    }

    fun signOut(context: Context) {
        active = null
        SessionVault(context.applicationContext).clear()
    }
}
