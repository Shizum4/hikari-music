// signing in to spotify and finding the spotify version of a song, for playing it through librespot

package com.mochyy.mochymusic.spotify

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.SystemClock
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.ServerSocket
import java.net.SocketTimeoutException
import java.net.URL
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.concurrent.ConcurrentHashMap
import kotlin.coroutines.coroutineContext

/** the spotify track a song was matched to, [durationSeconds] being what the player needs to size the stream */
internal data class SpotifyMatch(val id: String, val durationSeconds: Long)

internal class SpotifyPlayback private constructor(context: Context) {
    private val appContext = context.applicationContext
    private val directory = File(appContext.noBackupFilesDir, "spotify-account")
    private val credential = File(directory, "credentials.json")
    private val accountLock = Mutex()

    // songs already looked up, null being "no spotify version", so a queue isn't searched twice
    private val matches = ConcurrentHashMap<String, SpotifyMatch>()
    private val misses = ConcurrentHashMap.newKeySet<String>()
    // tracks that failed to start, so the song plays from youtube instead of failing again
    private val failed = ConcurrentHashMap.newKeySet<String>()

    fun hasFailed(id: String): Boolean = id in failed
    fun markFailed(id: String) { failed += id }

    /** a premium account was signed in to, and the native library is part of this build */
    val ready: Boolean get() = SpotifyNative.available && credential.isFile

    /** opens spotify's sign-in in the browser, then keeps the session for playback; throws if it fails or is cancelled */
    suspend fun connect(): Unit = accountLock.withLock {
        withContext(Dispatchers.IO) {
            check(SpotifyNative.available) { "This build has no Spotify playback library" }
            if (credential.isFile) return@withContext
            val token = authorize()
            SpotifyNative.connect(directory.path, CLIENT_ID, token)
            check(credential.isFile) { "Could not save the Spotify session" }
        }
    }

    suspend fun disconnect() = accountLock.withLock {
        withContext(Dispatchers.IO) {
            if (credential.exists() && !credential.delete()) throw IOException("Could not remove the Spotify session")
            matches.clear()
            misses.clear()
            if (SpotifyNative.available) SpotifyNative.disconnect()
        }
    }

    private fun restore() {
        if (!ready || SpotifyNative.connect(directory.path, CLIENT_ID, null).isBlank()) {
            throw IOException("Connect a Spotify Premium account first")
        }
    }

    /** the spotify version of a song by its title, artists and length, or null when there's no confident match */
    suspend fun match(songId: String, title: String, artists: String, durationSeconds: Long?): SpotifyMatch? {
        matches[songId]?.let { return it }
        if (songId in misses || artists.isBlank() || !ready) return null
        val found = withContext(Dispatchers.IO) {
            restore()
            val wantedTitle = key(title)
            val wantedArtist = key(artists).removeSuffix(" topic")
            val results = JSONArray(SpotifyNative.search("$title $artists"))
            (0 until results.length()).map { results.getJSONObject(it) }.firstOrNull { track ->
                val seconds = (track.getLong("duration_ms") + 999) / 1000
                wantedTitle == key(track.getString("title")) &&
                    wantedArtist == key(track.getString("artist")) &&
                    (durationSeconds == null || kotlin.math.abs(durationSeconds - seconds) <= 5)
            }?.let { SpotifyMatch(it.getString("id"), (it.getLong("duration_ms") + 999) / 1000) }
        }
        if (found == null) misses += songId else matches[songId] = found
        return found
    }

    /** a handle for [SpotifyNative.read], the song's decoded audio from [positionMs] on */
    fun stream(id: String, positionMs: Int): Long {
        restore()
        return SpotifyNative.open(id, positionMs)
    }

    private fun key(value: String): String =
        value.lowercase(java.util.Locale.ROOT).replace(Regex("[^\\p{L}\\p{N}]+"), " ").trim()

    private suspend fun authorize(): String {
        val verifier = nonce()
        val state = nonce()
        val challenge = base64(MessageDigest.getInstance("SHA-256").digest(verifier.encodeToByteArray()))
        return ServerSocket(CALLBACK_PORT, 5, InetAddress.getByName("127.0.0.1")).use { listener ->
            listener.soTimeout = 350
            val authorization = Uri.parse("https://accounts.spotify.com/authorize").buildUpon()
                .appendQueryParameter("client_id", CLIENT_ID)
                .appendQueryParameter("response_type", "code")
                .appendQueryParameter("show_dialog", "true")
                .appendQueryParameter("redirect_uri", CALLBACK)
                .appendQueryParameter("code_challenge_method", "S256")
                .appendQueryParameter("code_challenge", challenge)
                .appendQueryParameter("state", state)
                .appendQueryParameter("scope", "streaming user-read-private playlist-read-private user-library-read")
                .build()
            withContext(Dispatchers.Main) { openAuthorizationBrowser(authorization) }
            val deadline = SystemClock.elapsedRealtime() + 180_000
            while (SystemClock.elapsedRealtime() < deadline) {
                coroutineContext.ensureActive()
                val client = try {
                    listener.accept()
                } catch (_: SocketTimeoutException) {
                    continue
                }
                val code = client.use readCallback@{ socket ->
                    socket.soTimeout = 1500
                    val request = try {
                        val buffer = StringBuilder()
                        val input = socket.getInputStream()
                        while (buffer.length < 8192) {
                            val next = input.read()
                            if (next == -1 || next == 10) break
                            buffer.append(next.toChar())
                        }
                        buffer.toString()
                    } catch (_: IOException) {
                        return@readCallback null
                    }
                    val target = request.takeIf { it.startsWith("GET /login?") }
                        ?.substringAfter(' ')?.substringBefore(' ') ?: return@readCallback null
                    val callback = Uri.parse("http://127.0.0.1$target")
                    if (callback.getQueryParameter("state") != state) return@readCallback null
                    val body = "You can return to Hikari Music."
                    socket.getOutputStream().write(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: ${body.length}\r\nConnection: close\r\n\r\n$body".encodeToByteArray(),
                    )
                    callback.getQueryParameter("code") ?: throw IOException("Spotify sign-in was cancelled")
                }
                if (code != null) return@use exchange(code, verifier)
            }
            throw IOException("Spotify sign-in timed out")
        }
    }

    private fun openAuthorizationBrowser(authorization: Uri) {
        val manager = appContext.packageManager
        val view = Intent(Intent.ACTION_VIEW, authorization)
            .addCategory(Intent.CATEGORY_BROWSABLE)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val preferred = view.resolveActivity(manager)?.packageName
        val browser = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_APP_BROWSER)
        val packages = manager.queryIntentActivities(browser, 0)
            .map { it.activityInfo.packageName }
            .distinct()
            .sortedBy { it != preferred }
        for (name in packages) {
            try {
                appContext.startActivity(Intent(view).setPackage(name))
                return
            } catch (_: ActivityNotFoundException) {
                // try the next browser if this one cannot open the sign-in page
            }
        }
        throw IOException("No installed browser can open Spotify sign-in")
    }

    private fun exchange(code: String, verifier: String): String {
        val form = mapOf(
            "grant_type" to "authorization_code",
            "client_id" to CLIENT_ID,
            "redirect_uri" to CALLBACK,
            "code" to code,
            "code_verifier" to verifier,
        ).entries.joinToString("&") { (key, value) -> "$key=${Uri.encode(value)}" }
        val connection = URL("https://accounts.spotify.com/api/token").openConnection() as HttpURLConnection
        try {
            connection.requestMethod = "POST"
            connection.instanceFollowRedirects = false
            connection.connectTimeout = 10_000
            connection.readTimeout = 10_000
            connection.doOutput = true
            connection.setRequestProperty("Content-Type", "application/x-www-form-urlencoded")
            connection.outputStream.use { it.write(form.encodeToByteArray()) }
            if (connection.responseCode != 200) throw IOException("Spotify rejected the sign-in")
            return try {
                JSONObject(connection.inputStream.bufferedReader().use { it.readText() }).getString("access_token")
            } catch (_: JSONException) {
                throw IOException("Spotify did not return an access token")
            }
        } finally {
            connection.disconnect()
        }
    }

    private fun nonce(): String = base64(ByteArray(32).also(SecureRandom()::nextBytes))

    private fun base64(bytes: ByteArray): String =
        android.util.Base64.encodeToString(bytes, android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING or android.util.Base64.NO_WRAP)

    companion object {
        // a public oauth client (no secret), the same one the other Hikari Music app signs in with
        private const val CLIENT_ID = "65b708073fc0480ea92a077233ca87bd"
        private const val CALLBACK_PORT = 8989
        private const val CALLBACK = "http://127.0.0.1:$CALLBACK_PORT/login"

        /** the url a spotify song is played from; the length rides along because the stream is sized before it starts */
        const val Scheme = "hikari-spotify"

        fun uri(match: SpotifyMatch): Uri = Uri.parse("$Scheme://track/${match.id}?d=${match.durationSeconds}")

        @Volatile private var instance: SpotifyPlayback? = null

        fun get(context: Context): SpotifyPlayback =
            instance ?: synchronized(this) { instance ?: SpotifyPlayback(context).also { instance = it } }
    }
}
