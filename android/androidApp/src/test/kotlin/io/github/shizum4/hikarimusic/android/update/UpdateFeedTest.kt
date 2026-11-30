package io.github.shizum4.hikarimusic.android.update

import okhttp3.Request
import okhttp3.ResponseBody.Companion.toResponseBody
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayOutputStream

class UpdateFeedTest {
    @Test
    fun parsesPublisherFeedAndInitialGist() {
        assertNull(parseUpdateFeed("""{"version":"0.0.0"}"""))
        val feed = checkNotNull(parseUpdateFeed(publishedFeed))
        val release = parseReleaseMetadata(feed, releaseMetadata)
        assertEquals("0.1.1", release.version)
        assertEquals(1001, release.feed.versionCode)
        assertEquals("Fixture release", release.body)
        assertEquals(3L, release.apk.size)
    }

    @Test
    fun readsOptionalHighlights() {
        assertEquals(emptyList<UpdateHighlight>(), checkNotNull(parseUpdateFeed(publishedFeed)).highlights)
        val lit =
            publishedFeed.replaceFirst(
                "{",
                """{"highlights":[{"icon":"sync","title":"Sync page","text":"In Settings"},{"title":"Plain"}],""",
            )
        val feed = checkNotNull(parseUpdateFeed(lit))
        assertEquals(listOf(UpdateHighlight("sync", "Sync page", "In Settings"), UpdateHighlight(title = "Plain")), feed.highlights)
    }

    @Test
    fun rejectsMalformedFeedsAndUntrustedUrls() {
        for (invalid in listOf(
            publishedFeed.replace("1001", "1000"),
            publishedFeed.replace("1001", "\"1001\""),
            publishedFeed.replace("0.1.1", "0.1.1001"),
            publishedFeed.replace("0.1.1", "0.01.1"),
            publishedFeed.replace("https://", "http://"),
            publishedFeed.replace("github.com", "github.com.example.com"),
            publishedFeed.replace("/Shizum4/", "/OtherOwner/"),
            publishedFeed.replace(".apk\"", ".apk?redirect=elsewhere\""),
            publishedFeed.replace("2026-11-29T04:00:00Z", "bad date"),
            """{"version":"0.1.1"}""",
            """{"version":"0.0.0","url":"https://example.com/test.apk"}""",
        )) {
            assertTrue(invalid, runCatching { parseUpdateFeed(invalid) }.isFailure)
        }
        assertTrue(runCatching { " ".repeat(300_000).toResponseBody().updateMetadata() }.isFailure)
    }

    @Test
    fun rejectsMismatchedReleaseAssets() {
        val feed = checkNotNull(parseUpdateFeed(publishedFeed))
        for (invalid in listOf(
            releaseMetadata.replace("v0.1.1", "v0.1.2"),
            releaseMetadata.replace("\"draft\":false", "\"draft\":true"),
            releaseMetadata.replace("\"prerelease\":false", "\"prerelease\":true"),
            releaseMetadata.replace("\"uploaded\"", "\"new\""),
            releaseMetadata.replace("\"size\":3", "\"size\":536870913"),
            releaseMetadata.replace("sha256:$apkDigest", ""),
            releaseMetadata.replace("\"sha256:$apkDigest\"", "null"),
            releaseMetadata.replace(".apk\"", ".apk.exe\""),
        )) {
            assertTrue(invalid, runCatching { parseReleaseMetadata(feed, invalid) }.isFailure)
        }
    }

    @Test
    fun rejectsUntrustedAssetRedirects() {
        val request = Request.Builder().url(apkUrl).build()
        val destination = "https://release-assets.githubusercontent.com/release?id=42"
        assertEquals(destination, releaseAssetRedirect(request, destination).toString())
        for (invalid in listOf(
            "http://release-assets.githubusercontent.com/release",
            "https://release-assets.githubusercontent.com:8443/release",
            "https://user@release-assets.githubusercontent.com/release",
            "https://release-assets.githubusercontent.com.evil.test/release",
            "/Shizum4/another-project",
        )) {
            assertTrue(invalid, runCatching { releaseAssetRedirect(request, invalid) }.isFailure)
        }
    }

    @Test
    fun copiesOnlyApksWithTheExpectedLengthAndDigest() {
        val feed = checkNotNull(parseUpdateFeed(publishedFeed))
        val asset = parseReleaseMetadata(feed, releaseMetadata).apk
        val fixture = "abc".toByteArray()
        val output = ByteArrayOutputStream()
        copyVerifiedApk(fixture.inputStream(), output, asset) { }
        assertArrayEquals(fixture, output.toByteArray())
        for (invalid in listOf("ab", "abcd", "ABC")) {
            val failure = runCatching { copyVerifiedApk(invalid.byteInputStream(), null, asset) { } }.exceptionOrNull()
            assertTrue(invalid, failure is ApkIntegrityException)
        }
    }
}

private const val apkUrl = "https://github.com/Shizum4/hikari-music-updates/releases/download/v0.1.1/hikari-music-0.1.1.apk"
private const val apkDigest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"

private val publishedFeed =
    """
    {
        "version":"0.1.1",
        "versionCode":1001,
        "url":"$apkUrl",
        "notes":"Fixture release",
        "date":"2026-11-29T04:00:00Z",
        "linux":{"url":"https://example.test/linux.tar.gz","sha256":"ignored-by-android"}
    }
    """.trimIndent()

private val releaseMetadata =
    """
    {
        "tag_name":"v0.1.1",
        "draft":false,
        "prerelease":false,
        "assets":[
            {"name":"hikari-music-0.1.1.apk","state":"uploaded","size":3,"digest":"sha256:$apkDigest","browser_download_url":"$apkUrl"}
        ]
    }
    """.trimIndent()
