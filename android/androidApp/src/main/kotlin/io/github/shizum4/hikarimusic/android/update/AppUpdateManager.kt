package io.github.shizum4.hikarimusic.android.update

import android.Manifest
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.core.content.pm.PackageInfoCompat
import io.github.shizum4.hikarimusic.android.BuildConfig
import io.github.shizum4.hikarimusic.android.MainActivity
import io.github.shizum4.hikarimusic.android.R
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_notification_text
import io.github.shizum4.hikarimusic.shared.generated.resources.updates_notification_title
import io.github.shizum4.hikarimusic.shared.network.sharedOkHttpClient
import io.github.shizum4.hikarimusic.shared.settings.Settings
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import okhttp3.Call
import okhttp3.Request
import org.jetbrains.compose.resources.getString
import java.io.File
import java.security.MessageDigest
import java.util.concurrent.TimeUnit

internal sealed interface AppUpdateState {
    data object Idle : AppUpdateState

    data object Checking : AppUpdateState

    data class UpToDate(
        val checkedAt: Long,
    ) : AppUpdateState

    data class Available(
        val release: GitHubRelease,
    ) : AppUpdateState

    data class Downloading(
        val release: GitHubRelease,
        val progress: Int,
    ) : AppUpdateState

    data class Downloaded(
        val release: GitHubRelease,
        val file: File,
        val installing: Boolean = false,
    ) : AppUpdateState

    data class Error(
        val failure: UpdateFailure,
        val release: GitHubRelease? = null,
    ) : AppUpdateState
}

internal enum class UpdateFailure { CHECK, DOWNLOAD, DIGEST }

internal object AppUpdateManager {
    const val CHANNEL_ID = "updates"
    private const val NOTIFICATION_ID = 1400
    // the gist CDN caches latest.json for about 5 minutes, so checking sooner learns nothing
    private const val CHECK_INTERVAL_MILLIS = 5 * 60 * 1_000L
    private const val PREVIOUS_DOWNLOAD_MAX_AGE = 24 * 60 * 60 * 1_000L
    private const val MIN_FREE_SPACE_BYTES = 16L * 1024 * 1024
    private const val CACHE_SOURCE = "hikari-music-gist-v1"
    private const val APK_MIME_TYPE = "application/vnd.android.package-archive"

    val currentVersion: String = BuildConfig.VERSION_NAME

    private val client =
        sharedOkHttpClient
            .newBuilder()
            .followRedirects(false)
            .callTimeout(10, TimeUnit.MINUTES)
            .build()
    private val mutableState = MutableStateFlow<AppUpdateState>(AppUpdateState.Idle)
    private val operationMutex = Mutex()

    @Volatile private var activeDownload: Call? = null
    @Volatile private var downloadCancelled = false

    val state = mutableState.asStateFlow()

    suspend fun checkAtStartup(
        context: Context,
        networkEnabled: Boolean,
    ) = withContext(Dispatchers.IO) {
        if (!BuildConfig.UPDATER_ENABLED) return@withContext
        val now = System.currentTimeMillis()
        val lastAttempt = Settings.shared.lastUpdateCheckAttemptTimestamp
        val due =
            Settings.shared.updateCacheSource != CACHE_SOURCE ||
                lastAttempt !in 1..now || now - lastAttempt >= CHECK_INTERVAL_MILLIS ||
                // the first launch of a new version fetches its own release for Home's What's new card
                Settings.shared.lastRunAppVersion != currentVersion
        if (networkEnabled && due) {
            check(context, notify = Settings.shared.updateNotifications)
        } else {
            operationMutex.withLock {
                if (mutableState.value == AppUpdateState.Idle && Settings.shared.updateCacheSource == CACHE_SOURCE) {
                    cachedRelease(Settings.shared.cachedAvailableUpdateJson)
                        ?.takeIf { it.feed.versionCode > BuildConfig.VERSION_CODE }
                        ?.let { mutableState.value = AppUpdateState.Available(it) }
                }
            }
        }
    }

    suspend fun check(
        context: Context,
        notify: Boolean = false,
        crashRecovery: Boolean = false,
    ): GitHubRelease? =
        withContext(Dispatchers.IO) {
            operationMutex.withLock {
                if (!BuildConfig.UPDATER_ENABLED) return@withLock null
                val previous = mutableState.value
                if (previous !is AppUpdateState.Available && previous !is AppUpdateState.Downloaded &&
                    (previous !is AppUpdateState.Error || previous.release == null)
                ) {
                    mutableState.value = AppUpdateState.Checking
                }
                val previousAttempt = Settings.shared.lastUpdateCheckAttemptTimestamp
                if (!crashRecovery) {
                    if (Settings.shared.updateCacheSource != CACHE_SOURCE) {
                        Settings.shared.lastUpdateCheckTimestamp = 0L
                        Settings.shared.cachedAvailableUpdateJson = ""
                        Settings.shared.pendingUpdateReleaseJson = ""
                        Settings.shared.updateCacheSource = CACHE_SOURCE
                    }
                    Settings.shared.lastUpdateCheckAttemptTimestamp = System.currentTimeMillis()
                }
                try {
                    val feed = parseUpdateFeed(fetchMetadata(UPDATE_FEED_URL))
                    ensureActive()
                    val lookupInstalledRelease = !crashRecovery && Settings.shared.lastRunAppVersion != currentVersion
                    val published =
                        feed
                            ?.takeIf {
                                it.versionCode > BuildConfig.VERSION_CODE ||
                                    (lookupInstalledRelease && it.versionCode == BuildConfig.VERSION_CODE)
                            }?.let { parseReleaseMetadata(it, fetchMetadata(it.releaseApiUrl)) }
                    ensureActive()
                    val update = published?.takeIf { it.feed.versionCode > BuildConfig.VERSION_CODE }
                    val now = System.currentTimeMillis()
                    if (!crashRecovery) {
                        Settings.shared.lastUpdateCheckTimestamp = now
                        Settings.shared.cachedAvailableUpdateJson = update?.let { updateJson.encodeToString(it) }.orEmpty()
                        if (lookupInstalledRelease && published?.feed?.versionCode == BuildConfig.VERSION_CODE) {
                            Settings.shared.pendingUpdateReleaseJson = updateJson.encodeToString(published)
                        }
                    }
                    mutableState.value =
                        when {
                            update == null -> AppUpdateState.UpToDate(now)
                            previous is AppUpdateState.Downloaded && previous.release == update && previous.file.isFile -> previous
                            else -> AppUpdateState.Available(update)
                        }
                    if (notify && update != null) {
                        runCatching { notifyAvailable(context, update) }
                    }
                    update
                } catch (cancelled: CancellationException) {
                    if (!crashRecovery) Settings.shared.lastUpdateCheckAttemptTimestamp = previousAttempt
                    mutableState.value = previous
                    throw cancelled
                } catch (_: Exception) {
                    val known = when (previous) {
                        is AppUpdateState.Available -> previous.release
                        is AppUpdateState.Error -> previous.release
                        else -> cachedRelease(Settings.shared.cachedAvailableUpdateJson)
                    }?.takeIf { it.feed.versionCode > BuildConfig.VERSION_CODE }
                    mutableState.value = when (previous) {
                        is AppUpdateState.Downloaded -> previous
                        else -> AppUpdateState.Error(UpdateFailure.CHECK, known)
                    }
                    null
                }
            }
        }

    private fun fetchMetadata(url: String): String {
        val request = Request.Builder().url(url).header("Accept", "application/json").build()
        val call = client.newCall(request)
        call.timeout().timeout(30, TimeUnit.SECONDS)
        return call.execute().use { response ->
            check(response.code == 200)
            checkNotNull(response.body).updateMetadata()
        }
    }

    suspend fun download(
        context: Context,
        release: GitHubRelease,
        crashRecovery: Boolean = false,
    ) = withContext(Dispatchers.IO) {
        operationMutex.withLock {
            if (!BuildConfig.UPDATER_ENABLED) return@withLock
            val selected =
                when (val active = mutableState.value) {
                    is AppUpdateState.Available -> active.release
                    is AppUpdateState.Error -> active.release
                    else -> null
                }
            if (selected != release) return@withLock
            downloadCancelled = false
            mutableState.value = AppUpdateState.Downloading(release, 0)
            var partial: File? = null
            var output: File? = null
            var verified = false
            try {
                release.validate()
                check(release.feed.versionCode > BuildConfig.VERSION_CODE)
                val updateDir = File(context.cacheDir, if (crashRecovery) "updates/crash" else "updates/app")
                check(updateDir.isDirectory || updateDir.mkdirs())
                val expiry = System.currentTimeMillis() - PREVIOUS_DOWNLOAD_MAX_AGE
                updateDir.listFiles()?.filter { it.lastModified() < expiry }?.forEach(File::delete)
                check(updateDir.usableSpace > release.apk.size + MIN_FREE_SPACE_BYTES)

                val temp = File.createTempFile("hikari-music-", ".part", updateDir)
                partial = temp
                downloadAsset(release, temp) { progress ->
                    ensureActive()
                    mutableState.value = AppUpdateState.Downloading(release, progress)
                }
                ensureActive()
                if (downloadCancelled) return@withLock
                val apk = File(updateDir, temp.nameWithoutExtension + ".apk")
                check(temp.renameTo(apk))
                output = apk
                if (!verifyApkIdentity(context, apk, release.feed.versionCode)) throw ApkIntegrityException()
                ensureActive()
                if (downloadCancelled) return@withLock
                mutableState.value = AppUpdateState.Downloaded(release, apk)
                verified = true
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (!downloadCancelled) {
                    val reason = if (failure is ApkIntegrityException) UpdateFailure.DIGEST else UpdateFailure.DOWNLOAD
                    mutableState.value = AppUpdateState.Error(reason, release)
                }
            } finally {
                partial?.delete()
                if (!verified) output?.delete()
                activeDownload = null
                if (mutableState.value is AppUpdateState.Downloading) mutableState.value = AppUpdateState.Available(release)
            }
        }
    }

    private fun downloadAsset(
        release: GitHubRelease,
        partial: File,
        onProgress: (Int) -> Unit,
    ) {
        var request = Request.Builder().url(release.feed.url).build()
        repeat(4) {
            val call = client.newCall(request)
            activeDownload = call
            if (downloadCancelled) call.cancel()
            call.execute().use { response ->
                if (response.isRedirect) {
                    val target = releaseAssetRedirect(request, checkNotNull(response.header("Location")))
                    request = Request.Builder().url(target).build()
                } else {
                    check(response.code == 200)
                    val body = checkNotNull(response.body)
                    val length = body.contentLength()
                    if (length >= 0 && length != release.apk.size) throw ApkIntegrityException()
                    partial.outputStream().buffered().use { output ->
                        body.byteStream().use { copyVerifiedApk(it, output, release.apk, onProgress) }
                    }
                    return
                }
            }
        }
        error("Too many release asset redirects")
    }

    fun cancelDownload() {
        downloadCancelled = true
        activeDownload?.cancel()
    }

    // Before Android 8, the system installer checks the global unknown-sources setting.
    fun canInstallPackages(context: Context): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.O || context.packageManager.canRequestPackageInstalls()

    suspend fun install(
        context: Context,
        downloaded: AppUpdateState.Downloaded,
        crashRecovery: Boolean = false,
    ): Boolean =
        operationMutex.withLock {
            if (!BuildConfig.UPDATER_ENABLED || mutableState.value != downloaded || !canInstallPackages(context)) {
                return@withLock false
            }
            mutableState.value = downloaded.copy(installing = true)
            try {
                val valid =
                    withContext(Dispatchers.IO) {
                        try {
                            downloaded.file.inputStream().use { input ->
                                copyVerifiedApk(input, null, downloaded.release.apk) { ensureActive() }
                            }
                            verifyApkIdentity(context, downloaded.file, downloaded.release.feed.versionCode)
                        } catch (cancelled: CancellationException) {
                            throw cancelled
                        } catch (_: Exception) {
                            false
                        }
                    }
                if (!valid) {
                    downloaded.file.delete()
                    mutableState.value = AppUpdateState.Error(UpdateFailure.DIGEST, downloaded.release)
                    return@withLock false
                }
                val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", downloaded.file)
                val intent =
                    Intent(Intent.ACTION_VIEW)
                        .setDataAndType(uri, APK_MIME_TYPE)
                        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
                // Only the system installer receives the verified APK and its one-time read grant.
                val installer =
                    context.packageManager.queryIntentActivities(
                        intent,
                        PackageManager.MATCH_DEFAULT_ONLY or PackageManager.MATCH_SYSTEM_ONLY,
                    ).first { resolved ->
                        context.packageManager.checkPermission(Manifest.permission.INSTALL_PACKAGES, resolved.activityInfo.packageName) ==
                            PackageManager.PERMISSION_GRANTED
                    }.activityInfo
                intent.component = ComponentName(installer.packageName, installer.name)
                context.startActivity(intent)
                if (!crashRecovery) {
                    Settings.shared.pendingUpdateReleaseJson = updateJson.encodeToString(downloaded.release)
                }
                true
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                false
            } finally {
                if ((mutableState.value as? AppUpdateState.Downloaded)?.installing == true) {
                    mutableState.value = downloaded
                }
            }
        }

    fun pendingReleaseForInstalledVersion(): GitHubRelease? =
        cachedRelease(Settings.shared.pendingUpdateReleaseJson)?.takeIf { it.feed.versionCode == BuildConfig.VERSION_CODE }

    fun clearPendingRelease() {
        Settings.shared.pendingUpdateReleaseJson = ""
    }

    private fun cachedRelease(source: String): GitHubRelease? =
        runCatching { updateJson.decodeFromString<GitHubRelease>(source).also(GitHubRelease::validate) }.getOrNull()

    private suspend fun notifyAvailable(
        context: Context,
        release: GitHubRelease,
    ) {
        if (!Settings.shared.updateNotifications) return
        if (Settings.shared.lastNotifiedUpdateVersion == release.version) return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        val intent =
            Intent(context, MainActivity::class.java).apply {
                action = MainActivity.ACTION_UPDATES
                flags = Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP
            }
        val pendingIntent =
            PendingIntent.getActivity(
                context,
                NOTIFICATION_ID,
                intent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        val notification =
            NotificationCompat
                .Builder(context, CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(getString(Res.string.updates_notification_title, release.version))
                .setContentText(getString(Res.string.updates_notification_text))
                .setContentIntent(pendingIntent)
                .setAutoCancel(true)
                .build()
        context.getSystemService(NotificationManager::class.java).notify(NOTIFICATION_ID, notification)
        Settings.shared.lastNotifiedUpdateVersion = release.version
    }

    @Suppress("DEPRECATION")
    internal fun verifyApkIdentity(
        context: Context,
        file: File,
        versionCode: Int,
    ): Boolean =
        runCatching {
            val packageManager = context.packageManager
            val flags =
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                    // Android 9 and 10 only read archive signers when GET_SIGNATURES is set.
                    PackageManager.GET_SIGNING_CERTIFICATES or PackageManager.GET_SIGNATURES
                } else {
                    @Suppress("DEPRECATION")
                    PackageManager.GET_SIGNATURES
                }
            val archive = packageManager.getPackageArchiveInfo(file.absolutePath, flags) ?: return false
            if (archive.packageName != context.packageName ||
                PackageInfoCompat.getLongVersionCode(archive) != versionCode.toLong()
            ) {
                return false
            }
            val installed = packageManager.getPackageInfo(context.packageName, flags)
            signerDigestsMatch(
                installedCurrentSigners = installed.currentSignerBytes(),
                archiveCurrentSigners = archive.currentSignerBytes(),
                archiveSignerHistory = archive.signerHistoryBytes(),
            )
        }.getOrDefault(false)

    private fun PackageInfo.currentSignerBytes(): List<ByteArray> =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            signingInfo?.apkContentsSigners.orEmpty().map { it.toByteArray() }
        } else {
            @Suppress("DEPRECATION")
            signatures.orEmpty().map { it.toByteArray() }
        }

    // Signing key rotation history only exists from Android 9.
    private fun PackageInfo.signerHistoryBytes(): List<ByteArray> =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            signingInfo?.signingCertificateHistory.orEmpty().map { it.toByteArray() }
        } else {
            emptyList()
        }

    internal fun signerDigestsMatch(
        installedCurrentSigners: List<ByteArray>,
        archiveCurrentSigners: List<ByteArray>,
        archiveSignerHistory: List<ByteArray>,
    ): Boolean {
        if (installedCurrentSigners.isEmpty() || archiveCurrentSigners.isEmpty()) return false
        val installed = installedCurrentSigners.mapTo(mutableSetOf(), ::sha256)
        val archive = archiveCurrentSigners.mapTo(mutableSetOf(), ::sha256)
        if (installed.size != 1 || archive.size != 1) return installed == archive
        return installed == archive || archiveSignerHistory.any { sha256(it) in installed }
    }

    private fun sha256(value: ByteArray): String = MessageDigest.getInstance("SHA-256").digest(value).joinToString("") { "%02x".format(it) }

}
