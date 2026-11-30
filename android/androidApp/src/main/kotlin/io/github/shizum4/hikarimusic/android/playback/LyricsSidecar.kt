/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.android.playback

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.MediaStore
import androidx.core.net.toUri
import io.github.shizum4.hikarimusic.shared.api.lyrics.LyricsUtils
import timber.log.Timber
import java.io.File

/** The `.lrc` lyrics file kept next to a downloaded song in Music/Hikari, so other players and the PC find it too. */
internal object LyricsSidecar {
    private const val TAG = "LyricsSidecar"
    private const val PROVIDER = "com.android.externalstorage.documents"
    private const val ROOT = "primary:Music/Hikari"
    val pickerLocation: Uri = DocumentsContract.buildDocumentUri(PROVIDER, ROOT)

    fun grantFolder(context: Context, uri: Uri): Boolean {
        if (!matchesRoot(uri)) return false
        return runCatching {
            context.contentResolver.takePersistableUriPermission(
                uri,
                Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
            )
        }.isSuccess
    }

    fun hasFolderGrant(context: Context): Boolean = grantedTree(context) != null

    private fun matchesRoot(uri: Uri): Boolean =
        uri.authority == PROVIDER && DocumentsContract.isTreeUri(uri) && DocumentsContract.getTreeDocumentId(uri) == ROOT

    private fun grantedTree(context: Context): Uri? =
        context.contentResolver.persistedUriPermissions.firstOrNull {
            it.isReadPermission && it.isWritePermission && matchesRoot(it.uri)
        }?.uri

    private fun lyricsDirectoryId(relativePath: String): String? =
        relativePath.trimEnd('/').takeIf { it == "Music/Hikari" || it.startsWith("Music/Hikari/") }?.let { "primary:$it" }

    private fun findDocument(context: Context, tree: Uri, parentId: String, name: String): Uri? {
        val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, parentId)
        return context.contentResolver.query(
            children,
            arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME),
            null,
            null,
            null,
        )?.use { cursor ->
            while (cursor.moveToNext()) {
                if (cursor.getString(1) == name) return@use DocumentsContract.buildDocumentUriUsingTree(tree, cursor.getString(0))
            }
            null
        }
    }

    /** [audioPath] is the stored download: a MediaStore content URI, or a file path before Android 10. */
    fun write(
        context: Context,
        audioPath: String,
        lyrics: String,
    ) {
        val text = toLrc(lyrics) ?: return
        val (relativePath, name) = location(context, audioPath) ?: return
        delete(context, audioPath)
        runCatching {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || !audioPath.startsWith("content://")) {
                File(File(audioPath).parentFile, "$name.lrc").writeText(text)
                return
            }
            val tree = grantedTree(context)
            val parentId = lyricsDirectoryId(relativePath)
            if (tree != null && parentId != null) {
                val parent = DocumentsContract.buildDocumentUriUsingTree(tree, parentId)
                val uri = checkNotNull(DocumentsContract.createDocument(context.contentResolver, parent, "application/lrc", "$name.lrc"))
                try {
                    checkNotNull(context.contentResolver.openOutputStream(uri, "w")).use { it.write(text.encodeToByteArray()) }
                } catch (e: Exception) {
                    runCatching { DocumentsContract.deleteDocument(context.contentResolver, uri) }
                    throw e
                }
                return
            }
            val values =
                ContentValues().apply {
                    put(MediaStore.MediaColumns.DISPLAY_NAME, "$name.lrc")
                    put(MediaStore.MediaColumns.RELATIVE_PATH, relativePath)
                    put(MediaStore.MediaColumns.MIME_TYPE, "application/lrc")
                }
            val uri = checkNotNull(context.contentResolver.insert(filesUri(), values)) { "lrc insert failed" }
            try {
                checkNotNull(context.contentResolver.openOutputStream(uri, "w")).use { it.write(text.encodeToByteArray()) }
            } catch (e: Exception) {
                context.contentResolver.delete(uri, null, null)
                throw e
            }
        }.onFailure { Timber.tag(TAG).w(it, "could not save lyrics beside %s", audioPath) }
    }

    fun delete(
        context: Context,
        audioPath: String,
    ) {
        runCatching {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || !audioPath.startsWith("content://")) {
                File(File(audioPath).parentFile, "${File(audioPath).nameWithoutExtension}.lrc").delete()
                return
            }
            val (relativePath, name) = location(context, audioPath) ?: return
            val parentId = lyricsDirectoryId(relativePath)
            val tree = grantedTree(context)
            if (parentId != null && tree != null) {
                findDocument(context, tree, parentId, "$name.lrc")?.let {
                    DocumentsContract.deleteDocument(context.contentResolver, it)
                }
            }
            context.contentResolver.delete(
                filesUri(),
                "${MediaStore.MediaColumns.RELATIVE_PATH} = ? AND ${MediaStore.MediaColumns.DISPLAY_NAME} = ?",
                arrayOf(relativePath, "$name.lrc"),
            )
        }.onFailure { Timber.tag(TAG).w(it, "could not delete lyrics beside %s", audioPath) }
    }

    /** RELATIVE_PATH (with trailing slash, as MediaStore stores it) and file name without extension. */
    private fun location(
        context: Context,
        audioPath: String,
    ): Pair<String, String>? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || !audioPath.startsWith("content://")) {
            return "" to File(audioPath).nameWithoutExtension
        }
        return context.contentResolver
            .query(
                audioPath.toUri(),
                arrayOf(MediaStore.MediaColumns.RELATIVE_PATH, MediaStore.MediaColumns.DISPLAY_NAME),
                null,
                null,
                null,
            )?.use { cursor ->
                if (!cursor.moveToFirst()) return null
                cursor.getString(0) to cursor.getString(1).substringBeforeLast('.')
            }
    }

    private fun filesUri(): Uri = MediaStore.Files.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)

    /** Line-synced LRC from whatever format the provider returned; null when there are no timed lines. */
    internal fun toLrc(lyrics: String): String? {
        val lines = LyricsUtils.parseLyrics(lyrics).filterNot { it.isBackground }
        if (lines.isEmpty() || lines.all { it.time <= 0L }) return null
        return lines.joinToString("\n", postfix = "\n") { line ->
            val centis = line.time / 10
            "[%02d:%02d.%02d]%s".format(centis / 6000, centis / 100 % 60, centis % 100, line.text)
        }
    }
}
