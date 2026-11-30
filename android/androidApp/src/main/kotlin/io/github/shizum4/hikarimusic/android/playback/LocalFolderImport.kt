/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.android.playback

import android.content.Context
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import androidx.core.net.toUri
import io.github.shizum4.hikarimusic.shared.db.MusicDatabase
import io.github.shizum4.hikarimusic.shared.db.entities.CachedAudioEntity
import io.github.shizum4.hikarimusic.shared.db.entities.KIND_DOWNLOAD
import io.github.shizum4.hikarimusic.shared.db.upsertHistorySong
import io.github.shizum4.hikarimusic.shared.db.withDatabaseTransaction
import io.github.shizum4.hikarimusic.shared.model.AlbumTiny
import io.github.shizum4.hikarimusic.shared.model.ArtistTiny
import io.github.shizum4.hikarimusic.shared.model.SongItem
import io.github.shizum4.hikarimusic.shared.profiles.ProfileLibrary
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import kotlinx.datetime.TimeZone
import kotlinx.datetime.toLocalDateTime
import java.io.File
import java.io.InputStream
import java.security.MessageDigest
import kotlin.time.Clock

internal class LocalFolderImport(
    private val context: Context,
    private val database: MusicDatabase,
    private val downloads: AudioCacheManager,
) {
    data class FileEntry(val uri: Uri, val name: String, val size: Long)
    data class Plan(val tree: Uri, val source: Uri, val folder: String, val files: List<FileEntry>)

    private val resolver = context.contentResolver

    suspend fun inspect(tree: Uri): Plan =
        withContext(Dispatchers.IO) {
            require(tree.authority == "com.android.externalstorage.documents")
            val id = DocumentsContract.getTreeDocumentId(tree)
            val directory = id.substringAfter(':').trim('/')
            val destination = "Music/Hikari"
            require(directory.isNotEmpty() && directory.split('/').none { it == "." || it == ".." })
            if (id.startsWith("primary:", ignoreCase = true)) {
                require(!directory.equals(destination, ignoreCase = true))
                require(!directory.startsWith("$destination/", ignoreCase = true))
                require(!destination.startsWith("$directory/", ignoreCase = true))
            }
            val source = DocumentsContract.buildDocumentUriUsingTree(tree, id)
            resolver.query(source, arrayOf(Document.COLUMN_FLAGS), null, null, null)?.use {
                check(it.moveToFirst() && it.getInt(0) and Document.FLAG_SUPPORTS_DELETE != 0)
            } ?: error("Cannot read source folder")
            val files = listFiles(tree, id)
            require(files.isNotEmpty())
            Plan(tree, source, id, files)
        }

    /**
     * The original directory is removed by one provider operation, only after each published file
     * has been read back and the library index has committed. A failed delete leaves verified copies indexed.
     */
    suspend fun move(plan: Plan, profile: String): Boolean =
        withContext(Dispatchers.IO) {
            require(profile.isNotBlank() && ProfileLibrary.owner(database) == profile)
            require(inspect(plan.tree) == plan)
            val created = mutableListOf<String>()
            val entries = linkedMapOf<String, Pair<SongItem, CachedAudioEntity>>()
            val copied = mutableListOf<Pair<FileEntry, ImportDigest>>()
            var committed = false
            try {
                for (entry in plan.files) {
                    ensureActive()
                    val temp = File.createTempFile("hikari-import-", ".audio", context.cacheDir)
                    try {
                        val expected = input(entry).use { source ->
                            temp.outputStream().use { source.copyTo(it) }
                            temp.inputStream().use(InputStream::importDigest)
                        }
                        check(expected.size == entry.size)
                        val id = "local_${expected.sha256}"
                        copied += entry to expected
                        if (id in entries) continue
                        val song = readTags(temp, id, entry.name)
                        val old = database.dao().cachedAudio(id)?.takeIf { it.kind == KIND_DOWNLOAD }
                        if (old != null && runCatching { storedDigest(old.filePath) }.getOrNull() == expected) {
                            entries[id] = song to old
                            continue
                        }
                        val artist = song.artists.firstOrNull()?.name.orEmpty()
                        val (path, base) = hikariDownloadPath(artist, song.album?.name, song.title, song.trackNumber)
                        val extension = entry.name.substringAfterLast('.').lowercase()
                        val mime = requireNotNull(audioTypes[extension])
                        val target = downloads.publishSharedAudio(temp, path, "$base.$extension", mime, song.title, artist, song.album?.name)
                        created += target
                        check(storedDigest(target) == expected)
                        val now = System.currentTimeMillis()
                        entries[id] = song to CachedAudioEntity(
                            songId = id,
                            title = song.title,
                            artist = artist,
                            album = song.album?.name,
                            filePath = target,
                            mimeType = mime,
                            fileSize = expected.size,
                            cachedAt = now,
                            lastAccessedAt = now,
                            cacheLocation = AudioCacheManager.LOCATION_SHARED_MEDIA,
                            kind = KIND_DOWNLOAD,
                        )
                    } finally {
                        temp.delete()
                    }
                }

                check(inspect(plan.tree) == plan)
                val verifiedSources = copied.map { (file, expected) -> expected to { input(file) } }
                val verifiedTargets = entries.values.map { (song, target) ->
                    ImportDigest(target.fileSize, song.id.removePrefix("local_")) to { openStored(target.filePath) }
                }
                verifyImportCopies(verifiedSources + verifiedTargets) {
                    ensureActive()
                    withContext(NonCancellable) {
                        database.withDatabaseTransaction {
                            val dao = database.dao()
                            for ((song, entry) in entries.values) {
                                dao.upsertHistorySong(song)
                                dao.upsert(entry)
                                dao.updateDownloadedInfo(song.id, true, Clock.System.now().toLocalDateTime(TimeZone.UTC))
                            }
                            dao.hold(profile, entries.keys.toList(), System.currentTimeMillis())
                        }
                        committed = true
                        runCatching { DocumentsContract.deleteDocument(resolver, plan.source) }.getOrDefault(false)
                    }
                }
            } finally {
                if (!committed) created.forEach { path ->
                    runCatching {
                        if (path.startsWith("content://")) resolver.delete(path.toUri(), null, null) else File(path).delete()
                    }
                }
            }
        }

    private fun input(file: FileEntry): InputStream =
        checkNotNull(resolver.openInputStream(file.uri)) { "Could not open source file" }

    private fun storedDigest(path: String): ImportDigest = openStored(path).use(InputStream::importDigest)

    private fun openStored(path: String): InputStream =
        if (path.startsWith("content://")) {
            checkNotNull(resolver.openInputStream(path.toUri()))
        } else {
            File(path).inputStream()
        }

    private fun listFiles(tree: Uri, directoryId: String): List<FileEntry> {
        val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, directoryId)
        val directories = mutableListOf<String>()
        val files = mutableListOf<FileEntry>()
        checkNotNull(
            resolver.query(
                children,
                arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE),
                null,
                null,
                null,
            ),
        ).use { cursor ->
            while (cursor.moveToNext()) {
                val id = cursor.getString(0)
                check(id.startsWith("$directoryId/"))
                if (cursor.getString(2) == Document.MIME_TYPE_DIR) {
                    directories += id
                } else {
                    val name = cursor.getString(1)
                    val size = cursor.getLong(3)
                    require(size > 0 && name.substringAfterLast('.').lowercase() in audioTypes)
                    files += FileEntry(DocumentsContract.buildDocumentUriUsingTree(tree, id), name, size)
                }
            }
        }
        return (files + directories.flatMap { listFiles(tree, it) }).sortedBy { it.uri.toString() }
    }

    private fun readTags(file: File, id: String, name: String): SongItem =
        MediaMetadataRetriever().let { media ->
            try {
                media.setDataSource(file.path)
                fun tag(key: Int) = media.extractMetadata(key)?.trim()?.takeIf(String::isNotBlank)
                val artist = tag(MediaMetadataRetriever.METADATA_KEY_ARTIST)
                val album = tag(MediaMetadataRetriever.METADATA_KEY_ALBUM)
                SongItem(
                    id = id,
                    title = tag(MediaMetadataRetriever.METADATA_KEY_TITLE) ?: name.substringBeforeLast('.'),
                    thumbnail = null,
                    artists = listOfNotNull(artist?.let { ArtistTiny(null, it) }),
                    album = album?.let { AlbumTiny("local_album_${importKey(artist.orEmpty(), it)}", it) },
                    duration = tag(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull()?.div(1000),
                    trackNumber = tag(MediaMetadataRetriever.METADATA_KEY_CD_TRACK_NUMBER)?.substringBefore('/')?.toIntOrNull(),
                    isLocal = true,
                )
            } finally {
                media.release()
            }
        }

    companion object {
        private val audioTypes = mapOf(
            "m4a" to "audio/mp4",
            "aac" to "audio/aac",
            "mp3" to "audio/mpeg",
            "flac" to "audio/flac",
            "ogg" to "audio/ogg",
            "opus" to "audio/ogg",
            "wav" to "audio/wav",
        )
    }
}

internal data class ImportDigest(val size: Long, val sha256: String)

internal fun InputStream.importDigest(): ImportDigest {
    val digest = MessageDigest.getInstance("SHA-256")
    val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
    var size = 0L
    while (true) {
        val count = read(buffer)
        if (count < 0) break
        digest.update(buffer, 0, count)
        size += count
    }
    return ImportDigest(size, digest.digest().toHexString())
}

internal suspend fun <T> verifyImportCopies(
    checks: List<Pair<ImportDigest, () -> InputStream>>,
    commit: suspend () -> T,
): T {
    for ((expected, open) in checks) {
        check(open().use(InputStream::importDigest) == expected) { "Import file changed" }
    }
    return commit()
}

private fun importKey(vararg parts: String): String =
    parts.joinToString("\u0000").byteInputStream().use(InputStream::importDigest).sha256
