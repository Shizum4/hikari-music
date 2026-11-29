/**
 * Hikari Music, GPL-3.0
 */

package com.metrolist.android.playback

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import androidx.core.net.toUri
import com.metrolist.shared.api.lyrics.LyricsUtils
import timber.log.Timber
import java.io.File

/** The `.lrc` lyrics file kept next to a downloaded song in Music/Hikari, so other players and the PC find it too. */
internal object LyricsSidecar {
    private const val TAG = "LyricsSidecar"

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
            val values =
                ContentValues().apply {
                    put(MediaStore.MediaColumns.DISPLAY_NAME, "$name.lrc")
                    put(MediaStore.MediaColumns.RELATIVE_PATH, relativePath)
                    put(MediaStore.MediaColumns.MIME_TYPE, "application/lrc")
                }
            val uri = checkNotNull(context.contentResolver.insert(filesUri(), values)) { "lrc insert failed" }
            checkNotNull(context.contentResolver.openOutputStream(uri, "w")).use { it.write(text.encodeToByteArray()) }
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
