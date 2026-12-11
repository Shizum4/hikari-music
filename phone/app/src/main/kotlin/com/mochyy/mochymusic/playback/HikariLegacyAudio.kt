package com.mochyy.mochymusic.playback

import android.content.Context
import android.net.Uri
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.BaseDataSource
import androidx.media3.datasource.DataSpec
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import java.io.EOFException
import java.io.File
import java.io.IOException
import java.io.RandomAccessFile

@Serializable
internal data class HikariLegacyAudio(val spans: List<Span>) {
    @Serializable
    data class Span(val path: String, val offset: Long, val length: Long, val fileLength: Long)

    val length: Long
        get() = spans.fold(0L) { total, span -> Math.addExact(total, span.length) }

    fun read(position: Long, buffer: ByteArray, offset: Int, length: Int): Int {
        var start = 0L
        for (span in spans) {
            val end = start + span.length
            if (position < end) {
                return RandomAccessFile(span.path, "r").use { input ->
                    input.seek(span.offset + position - start)
                    input.read(buffer, offset, minOf(length.toLong(), end - position).toInt())
                }.also { if (it < 0) throw EOFException("The existing Hikari download is incomplete") }
            }
            start = end
        }
        return -1
    }

    companion object {
        const val Scheme = "legacy-audio"

        fun open(filesDir: File, manifest: File): HikariLegacyAudio {
            val owner = filesDir.canonicalFile
            require(manifest.canonicalFile.parentFile == File(owner, "legacy-audio") && manifest.extension == "legacy")
            require(manifest.length() in 1..1_048_576) { "Invalid Hikari audio manifest" }
            val audio = Json.decodeFromString<HikariLegacyAudio>(manifest.readText())
            require(audio.spans.isNotEmpty()) { "Empty Hikari audio manifest" }
            val roots = listOf(File(owner, "download").path, File(owner, "exoplayer").path)
            val spans = audio.spans.map { span ->
                val file = File(span.path).canonicalFile
                require(roots.any { file.path.startsWith(it + File.separator) }) { "Invalid legacy audio path" }
                require(span.offset >= 0 && span.length > 0 && span.fileLength >= span.length &&
                    span.offset <= span.fileLength - span.length) { "Invalid legacy audio span" }
                if (!file.isFile || file.length() != span.fileLength) {
                    throw IOException("The existing Hikari download is incomplete")
                }
                span.copy(path = file.path)
            }
            return HikariLegacyAudio(spans)
        }
    }
}

@UnstableApi
internal class HikariLegacyAudioDataSource(private val context: Context) : BaseDataSource(false) {
    private var openedUri: Uri? = null
    private var audio: HikariLegacyAudio? = null
    private var position = 0L
    private var remaining = 0L

    override fun getUri(): Uri? = openedUri

    override fun open(dataSpec: DataSpec): Long {
        transferInitializing(dataSpec)
        val path = dataSpec.uri.path ?: throw IOException("Missing Hikari audio file")
        val source = HikariLegacyAudio.open(context.filesDir, File(path))
        val length = source.length
        position = dataSpec.position
        if (position > length) throw EOFException("Seek past the end of the Hikari download")
        remaining = length - position
        if (dataSpec.length != C.LENGTH_UNSET.toLong()) remaining = minOf(remaining, dataSpec.length)
        audio = source
        openedUri = dataSpec.uri
        transferStarted(dataSpec)
        return remaining
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        if (length == 0) return 0
        if (remaining == 0L) return C.RESULT_END_OF_INPUT
        val count = checkNotNull(audio).read(position, buffer, offset, minOf(length.toLong(), remaining).toInt())
        if (count < 0) throw EOFException("The existing Hikari download is incomplete")
        remaining -= count
        position += count
        bytesTransferred(count)
        return count
    }

    override fun close() {
        audio = null
        if (openedUri != null) {
            openedUri = null
            transferEnded()
        }
    }
}
