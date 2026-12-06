package io.github.shizum4.hikarimusic.android.spotify

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.annotation.Keep
import io.github.shizum4.hikarimusic.shared.model.AlbumTiny
import io.github.shizum4.hikarimusic.shared.model.ArtistTiny
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.spotify.SpotifySearchSource
import io.github.shizum4.hikarimusic.shared.youtube.playback.PlaybackResource
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONArray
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
import kotlin.coroutines.coroutineContext

@Keep
internal object SpotifyNative {
    init {
        System.loadLibrary("hikari_spotify")
    }

    external fun connect(directory: String, clientId: String, token: String?): String
    external fun disconnect()
    external fun search(query: String): String
    external fun track(id: String): String
    external fun collection(uri: String): String

    external fun library(view: String): String

    external fun editLibrary(
        uri: String,
        playlist: String?,
        occurrence: Int,
        saved: Boolean,
    )

    external fun open(id: String, positionMs: Int): Long
    external fun read(handle: Long): ByteArray?
    external fun close(handle: Long)
}

internal data class SpotifyLibraryEntry(
    val uri: String,
    val title: String?,
    val canEdit: Boolean,
)

internal class SpotifyPlayback(
    private val context: Context,
) : SpotifySearchSource {
    private val directory = File(context.noBackupFilesDir, "spotify-account")
    private val credential = File(directory, "credentials.json")
    private val preferences = context.getSharedPreferences("spotify-account", Context.MODE_PRIVATE)
    private val accountLock = Mutex()
    val fullAccount: Boolean get() = configured && preferences.getBoolean("full", false)
    override val configured: Boolean get() = credential.isFile
    private val fullAccountState = MutableStateFlow(fullAccount)
    val fullAccountEnabled = fullAccountState.asStateFlow()

    suspend fun connectAccount(full: Boolean): String = accountLock.withLock {
        withContext(Dispatchers.IO) {
            check(!configured) { "Disconnect Spotify before signing in again" }
            val token = authorize()
            saveAccountMode(full)
            SpotifyNative.connect(directory.path, CLIENT_ID, token).also {
                check(configured) { "Could not save the Spotify session" }
                fullAccountState.value = fullAccount
            }
        }
    }

    suspend fun setFullAccount(full: Boolean) = accountLock.withLock {
        withContext(Dispatchers.IO) {
            check(configured) { "Connect Spotify first" }
            saveAccountMode(full)
            fullAccountState.value = fullAccount
        }
    }

    private fun saveAccountMode(full: Boolean) {
        if (!preferences.edit().putBoolean("full", full).commit()) {
            throw IOException("Could not save the Spotify account mode")
        }
    }

    suspend fun disconnect() = accountLock.withLock {
        withContext(Dispatchers.IO) {
            if (credential.exists() && !credential.delete()) throw IOException("Could not remove the Spotify session")
            fullAccountState.value = false
            preferences.edit().remove("full").apply()
            SpotifyNative.disconnect()
        }
    }

    private fun restore() {
        if (!configured || SpotifyNative.connect(directory.path, CLIENT_ID, null).isBlank()) {
            throw IOException("Connect a Spotify Premium account first")
        }
    }

    override suspend fun searchSongs(query: String): List<SongItem> =
        withContext(Dispatchers.IO) {
            if (!configured) return@withContext emptyList()
            restore()
            SpotifyNative.search(query).songs()
        }

    suspend fun track(id: String): SongItem = withContext(Dispatchers.IO) {
        restore()
        JSONObject(SpotifyNative.track(id)).song()
    }

    suspend fun collection(uri: String): List<SongItem> = withContext(Dispatchers.IO) {
        restore()
        SpotifyNative.collection(uri).songs()
    }

    suspend fun libraryEntries(section: String): List<SpotifyLibraryEntry> =
        readLibrary(section) { result ->
            val entries = JSONArray(result)
            List(entries.length()) { index ->
                val entry = entries.getJSONObject(index)
                SpotifyLibraryEntry(
                    uri = entry.getString("uri"),
                    title = if (entry.isNull("title")) null else entry.getString("title"),
                    canEdit = entry.getBoolean("can_edit"),
                )
            }
        }

    suspend fun librarySongs(uri: String): List<SongItem> = readLibrary(uri) { it.songs() }

    private suspend fun <T> readLibrary(
        view: String,
        parse: (String) -> T,
    ): T =
        withContext(Dispatchers.IO) {
            check(fullAccount) { "Connect Spotify in Full account mode first" }
            restore()
            parse(SpotifyNative.library(view))
        }

    suspend fun editLibrary(
        uri: String,
        saved: Boolean,
        playlist: String? = null,
        occurrence: Int = 0,
    ) {
        accountLock.withLock {
            withContext(Dispatchers.IO) {
                check(fullAccount) { "Connect Spotify in Full account mode first" }
                restore()
                SpotifyNative.editLibrary(uri, playlist, occurrence, saved)
            }
        }
    }

    suspend fun preferredTrack(original: SongItem): SongItem? {
        val credited = original.artists.joinToString(", ") { it.name }
        if (credited.isBlank()) return null
        val title = recordingKey(original.title)
        val artist = recordingKey(credited).removeSuffix(" topic")
        return searchSongs("${original.title} $credited").firstOrNull { candidate ->
            title == recordingKey(candidate.title) &&
                artist == recordingKey(candidate.artists.joinToString(", ") { it.name }) &&
                (original.duration == null || candidate.duration == null ||
                    kotlin.math.abs(original.duration!! - candidate.duration!!) <= 5)
        }
    }

    private fun recordingKey(value: String): String =
        value.lowercase(java.util.Locale.ROOT).replace(Regex("[^\\p{L}\\p{N}]+"), " ").trim()

    fun stream(id: String, positionMs: Int): Long {
        restore()
        return SpotifyNative.open(id, positionMs)
    }

    private suspend fun authorize(): String {
        val verifier = nonce()
        val state = nonce()
        val challenge = base64(MessageDigest.getInstance("SHA-256").digest(verifier.encodeToByteArray()))
        return ServerSocket(8989, 5, InetAddress.getByName("127.0.0.1")).use { listener ->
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
            withContext(Dispatchers.Main) {
                openAuthorizationBrowser(authorization)
            }
            val deadline = android.os.SystemClock.elapsedRealtime() + 180_000
            while (android.os.SystemClock.elapsedRealtime() < deadline) {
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
        val manager = context.packageManager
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
                context.startActivity(Intent(view).setPackage(name))
                return
            } catch (_: ActivityNotFoundException) {
                // Try the next browser if this one cannot open the authorization URL.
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
            } catch (_: org.json.JSONException) {
                throw IOException("Spotify did not return an access token")
            }
        } finally {
            connection.disconnect()
        }
    }

    private fun nonce(): String = base64(ByteArray(32).also(SecureRandom()::nextBytes))

    private fun base64(bytes: ByteArray): String =
        android.util.Base64.encodeToString(bytes, android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING or android.util.Base64.NO_WRAP)

    private fun String.songs(): List<SongItem> {
        val tracks = JSONArray(this)
        return List(tracks.length()) { tracks.getJSONObject(it).song() }
    }

    private fun JSONObject.song() = SongItem(
        id = "spotify:${getString("id")}",
        title = getString("title"),
        thumbnail = if (isNull("cover")) null else getString("cover"),
        artists = listOf(ArtistTiny(null, getString("artist"))),
        album = AlbumTiny(null, getString("album")),
        duration = (getLong("duration_ms") + 999) / 1000,
        isExplicit = getBoolean("explicit"),
    )

    companion object {
        private const val CLIENT_ID = "65b708073fc0480ea92a077233ca87bd"
        private const val CALLBACK = "http://127.0.0.1:8989/login"
    }
}

internal fun SongItem.spotifyResource(queueId: String = id): PlaybackResource =
    PlaybackResource(
        videoId = queueId,
        url = "hikari-spotify://track/${id.removePrefix("spotify:")}",
        headers = emptyMap(),
        loudnessDb = null,
        expiresAt = null,
        mimeType = "audio/wav",
        sampleRate = 44_100,
        durationSeconds = duration,
        clientName = "Spotify",
        requireBoundedRange = false,
    )
