package io.github.shizum4.hikarimusic.android.update

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import okhttp3.HttpUrl
import okhttp3.Request
import okhttp3.ResponseBody
import java.io.InputStream
import java.io.OutputStream
import java.security.MessageDigest
import java.time.Instant

internal const val UPDATE_FEED_URL =
    "https://gist.githubusercontent.com/Shizum4/4b2644feace011a640e749450235ad33/raw/latest.json"
private const val RELEASE_REPO = "Shizum4/hikari-music-updates"
private const val MAX_METADATA_BYTES = 256L * 1024
private const val MAX_APK_BYTES = 512L * 1024 * 1024
private val versionPattern = Regex("(0|[1-9][0-9]{0,3})\\.(0|[1-9][0-9]{0,2})\\.(0|[1-9][0-9]{0,2})")
private val sha256Pattern = Regex("sha256:[0-9a-fA-F]{64}")
internal val updateJson = Json { ignoreUnknownKeys = true }

/** One line of a release's highlights: an icon name from `latest.json`, a title and a short line. */
@Serializable
internal data class UpdateHighlight(
    val icon: String = "",
    val title: String = "",
    val text: String = "",
)

@Serializable
internal data class UpdateFeed(
    val version: String,
    val versionCode: Int,
    val url: String,
    val notes: String,
    val date: String,
    /** What the release brings, for the update splash and Home's What's new card; publish.sh fills it. */
    val highlights: List<UpdateHighlight> = emptyList(),
) {
    val apkName: String get() = "hikari-music-$version.apk"
    val releaseApiUrl: String get() = "https://api.github.com/repos/$RELEASE_REPO/releases/tags/v$version"

    fun validate() {
        val (major, minor, patch) = checkNotNull(versionPattern.matchEntire(version)).destructured
        val encoded = major.toLong() * 1_000_000 + minor.toInt() * 1_000 + patch.toInt()
        check(encoded in 1..2_100_000_000 && encoded == versionCode.toLong())
        check(url == "https://github.com/$RELEASE_REPO/releases/download/v$version/$apkName")
        Instant.parse(date)
    }
}

@Serializable
internal data class GitHubRelease(
    val feed: UpdateFeed,
    val apk: GitHubReleaseAsset,
) {
    val version: String get() = feed.version
    val body: String get() = feed.notes
    val publishedAt: String get() = feed.date

    fun validate() {
        feed.validate()
        check(apk.matches(feed))
    }
}

@Serializable
internal data class GitHubReleaseAsset(
    val name: String,
    val state: String,
    val size: Long,
    val digest: String,
    @SerialName("browser_download_url") val downloadUrl: String,
) {
    fun matches(feed: UpdateFeed): Boolean =
        name == feed.apkName && state == "uploaded" && size in 1..MAX_APK_BYTES &&
            sha256Pattern.matches(digest) && downloadUrl == feed.url
}

@Serializable
private data class GitHubReleaseMetadata(
    @SerialName("tag_name") val tagName: String,
    val draft: Boolean,
    val prerelease: Boolean,
    val assets: List<GitHubReleaseAssetMetadata>,
)

@Serializable
private data class GitHubReleaseAssetMetadata(
    val name: String,
    val state: String,
    val size: Long,
    val digest: String? = null,
    @SerialName("browser_download_url") val downloadUrl: String,
)

internal fun parseUpdateFeed(source: String): UpdateFeed? {
    val root = updateJson.decodeFromString<JsonObject>(source)
    if (root == mapOf("version" to JsonPrimitive("0.0.0"))) return null
    check((root["versionCode"] as? JsonPrimitive)?.isString == false)
    check(listOf("version", "url", "notes", "date").all { (root[it] as? JsonPrimitive)?.isString == true })
    return updateJson.decodeFromJsonElement(UpdateFeed.serializer(), root).also(UpdateFeed::validate)
}

internal fun parseReleaseMetadata(
    feed: UpdateFeed,
    source: String,
): GitHubRelease {
    val metadata = updateJson.decodeFromString<GitHubReleaseMetadata>(source)
    check(!metadata.draft && !metadata.prerelease && metadata.tagName == "v${feed.version}")
    val match = metadata.assets.single { it.name == feed.apkName }
    val apk = GitHubReleaseAsset(match.name, match.state, match.size, checkNotNull(match.digest), match.downloadUrl)
    return GitHubRelease(feed, apk).also(GitHubRelease::validate)
}

internal fun ResponseBody.updateMetadata(): String {
    check(contentLength() <= MAX_METADATA_BYTES)
    val bytes = source()
    check(!bytes.request(MAX_METADATA_BYTES + 1))
    return bytes.readUtf8()
}

internal fun releaseAssetRedirect(
    request: Request,
    location: String,
): HttpUrl {
    val url = checkNotNull(request.url.resolve(location))
    check(url.isHttps && url.port == 443 && url.username.isEmpty() && url.password.isEmpty())
    check(url.host == "release-assets.githubusercontent.com" || url.host == "objects.githubusercontent.com")
    return url
}

internal class ApkIntegrityException : Exception()

internal fun copyVerifiedApk(
    input: InputStream,
    output: OutputStream?,
    asset: GitHubReleaseAsset,
    onProgress: (Int) -> Unit,
) {
    val digest = MessageDigest.getInstance("SHA-256")
    val buffer = ByteArray(64 * 1024)
    var downloaded = 0L
    while (true) {
        val count = input.read(buffer)
        if (count < 0) break
        downloaded += count
        if (downloaded > asset.size) throw ApkIntegrityException()
        output?.write(buffer, 0, count)
        digest.update(buffer, 0, count)
        onProgress((downloaded * 100 / asset.size).toInt())
    }
    val actual = digest.digest().joinToString("") { "%02x".format(it) }
    if (downloaded != asset.size || !actual.equals(asset.digest.removePrefix("sha256:"), ignoreCase = true)) {
        throw ApkIntegrityException()
    }
}
