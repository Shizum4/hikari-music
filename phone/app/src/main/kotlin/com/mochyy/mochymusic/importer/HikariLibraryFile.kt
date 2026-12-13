// HikariLibraryFile.kt

package com.mochyy.mochymusic.importer

import android.content.ContentValues
import android.content.Context
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import timber.log.Timber
import java.io.File

/**
 * the Hikari library as one csv in Documents/Hikari Music, outside the app's own storage so it survives an uninstall.
 * Liked songs and playlists are plain rows (the same csv Hikari exports by hand), and the few "Meta" rows at the end carry
 * what setup needs to be skipped after a reinstall. The name and the photo are never written here.
 */
object HikariLibraryFile {
    const val FolderName = "Hikari Music"
    const val FileName = "Hikari Music library.csv"
    const val MetaType = "Meta"
    private const val Tag = "HikariLibraryFile"
    private const val RelativePath = "Documents/$FolderName/"

    /** the file by its plain path; reading and writing here works with all files access, or on phones before android 10 */
    fun plainFile(): File = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOCUMENTS), "$FolderName/$FileName")

    /** true when plain files work: all files access on android 11+, the storage permission is not asked for here */
    fun hasAllFilesAccess(): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) Environment.isExternalStorageManager() else Build.VERSION.SDK_INT < Build.VERSION_CODES.Q

    /** the saved library, or null when there isn't one this app can reach */
    fun read(context: Context): String? {
        runCatching {
            val file = plainFile()
            if (file.isFile && file.canRead()) file.readText(Charsets.UTF_8).takeIf { it.isNotBlank() }?.let { return it }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            runCatching {
                val uri = findEntry(context) ?: return null
                context.contentResolver.openInputStream(uri)?.bufferedReader(Charsets.UTF_8)?.use { it.readText() }
                    ?.takeIf { it.isNotBlank() }?.let { return it }
            }.onFailure { Timber.tag(Tag).w(it, "Couldn't read the library file through the media store") }
        }
        return null
    }

    /** replaces the saved library; false when neither way of writing worked */
    fun write(context: Context, csv: String): Boolean {
        if (hasAllFilesAccess()) {
            val done = runCatching {
                val file = plainFile()
                file.parentFile?.mkdirs()
                // written beside it first, so a crash halfway never leaves half a library
                val temp = File(file.parentFile, "$FileName.tmp")
                temp.writeText(csv, Charsets.UTF_8)
                if (file.exists()) file.delete()
                temp.renameTo(file) || run { file.writeText(csv, Charsets.UTF_8); temp.delete(); true }
            }.onFailure { Timber.tag(Tag).w(it, "Couldn't write the library file") }.getOrDefault(false)
            if (done) return true
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            return runCatching {
                val resolver = context.contentResolver
                val uri = findEntry(context) ?: resolver.insert(
                    MediaStore.Files.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY),
                    ContentValues().apply {
                        put(MediaStore.MediaColumns.DISPLAY_NAME, FileName)
                        put(MediaStore.MediaColumns.MIME_TYPE, "text/csv")
                        put(MediaStore.MediaColumns.RELATIVE_PATH, RelativePath)
                    },
                ) ?: return false
                // "wt" cuts the old text off first, a plain "w" would leave its tail behind a shorter library
                resolver.openOutputStream(uri, "wt")?.bufferedWriter(Charsets.UTF_8)?.use { it.write(csv) } != null
            }.onFailure { Timber.tag(Tag).w(it, "Couldn't write the library file through the media store") }.getOrDefault(false)
        }
        return false
    }

    private fun findEntry(context: Context): android.net.Uri? {
        val collection = MediaStore.Files.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
        return context.contentResolver.query(
            collection,
            arrayOf(MediaStore.MediaColumns._ID),
            "${MediaStore.MediaColumns.DISPLAY_NAME} = ? AND ${MediaStore.MediaColumns.RELATIVE_PATH} = ?",
            arrayOf(FileName, RelativePath),
            null,
        )?.use { cursor ->
            if (cursor.moveToFirst()) android.content.ContentUris.withAppendedId(collection, cursor.getLong(0)) else null
        }
    }

    /** the library csv with the meta rows added at the end, in the same columns so any spreadsheet shows them neatly */
    fun withMeta(csv: String, meta: Map<String, String>): String = buildString {
        append(csv.trimEnd('\r', '\n')).append("\r\n")
        for ((key, value) in meta) {
            // Type, Playlist name (the key) and Track name (the value); the importer skips types it doesn't know
            listOf(MetaType, key, value, "", "", "", "", "").joinTo(this, ",") { quote(it) }
            append("\r\n")
        }
    }

    /** the meta rows of a saved library, by key */
    fun metaOf(csv: String): Map<String, String> {
        val found = linkedMapOf<String, String>()
        for (line in csv.lineSequence()) {
            if (!line.startsWith(MetaType + ",")) continue
            val cells = splitLine(line)
            val key = cells.getOrNull(1).orEmpty()
            if (key.isNotEmpty()) found[key] = cells.getOrNull(2).orEmpty()
        }
        return found
    }

    /** how many song rows (anything that isn't the header or a meta row) a library csv holds */
    fun rowCount(csv: String): Int = csv.lineSequence().drop(1).count { it.isNotBlank() && !it.startsWith(MetaType + ",") }

    private fun quote(field: String): String =
        if (field.any { it == ',' || it == '"' || it == '\n' || it == '\r' }) "\"" + field.replace("\"", "\"\"") + "\"" else field

    // meta rows never hold line breaks, so one line is one row
    private fun splitLine(line: String): List<String> {
        val cells = mutableListOf<String>()
        val cell = StringBuilder()
        var quoted = false
        var i = 0
        while (i < line.length) {
            val c = line[i]
            when {
                quoted && c == '"' && i + 1 < line.length && line[i + 1] == '"' -> { cell.append('"'); i++ }
                c == '"' -> quoted = !quoted
                c == ',' && !quoted -> { cells.add(cell.toString()); cell.clear() }
                c == '\r' -> Unit
                else -> cell.append(c)
            }
            i++
        }
        cells.add(cell.toString())
        return cells
    }
}
