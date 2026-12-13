// plays a spotify song through the player: librespot's decoded audio, wrapped in a wav header so the player can size and seek it

package com.mochyy.mochymusic.spotify

import android.net.Uri
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.BaseDataSource
import androidx.media3.datasource.DataSpec
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.ByteOrder

@UnstableApi
internal class SpotifyDataSource(private val spotify: SpotifyPlayback) : BaseDataSource(true) {
    private var uri: Uri? = null
    private var handle = 0L
    private var chunk = ByteArray(0)
    private var offset = 0
    private var skipBytes = 0
    private var remaining = 0L

    override fun getUri(): Uri? = uri

    override fun open(dataSpec: DataSpec): Long {
        transferInitializing(dataSpec)
        val durationSeconds = dataSpec.uri.getQueryParameter("d")?.toLongOrNull() ?: throw IOException("Spotify track length is missing")
        val pcmLength = Math.multiplyExact(durationSeconds, BYTES_PER_SECOND.toLong())
        if (pcmLength <= 0 || pcmLength > Int.MAX_VALUE - HEADER_SIZE) throw IOException("Spotify track duration is invalid")
        val length = HEADER_SIZE + pcmLength
        if (dataSpec.position > length) throw IOException("Spotify stream seek is out of range")

        val audioOffset = (dataSpec.position - HEADER_SIZE).coerceAtLeast(0)
        val startMs = audioOffset * 1000 / BYTES_PER_SECOND
        skipBytes = (audioOffset - startMs * SAMPLE_RATE / 1000 * FRAME_SIZE).toInt()
        remaining = length - dataSpec.position
        if (dataSpec.length != C.LENGTH_UNSET.toLong()) remaining = minOf(remaining, dataSpec.length)
        if (remaining > 0) {
            val id = dataSpec.uri.lastPathSegment ?: throw IOException("Spotify track ID is missing")
            handle = try {
                spotify.stream(id, startMs.toInt())
            } catch (error: IOException) {
                spotify.markFailed(id)
                throw error
            }
        }
        if (dataSpec.position < HEADER_SIZE) {
            chunk = waveHeader(pcmLength.toInt())
            offset = dataSpec.position.toInt()
        }
        uri = dataSpec.uri
        transferStarted(dataSpec)
        return remaining
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        if (length == 0) return 0
        if (remaining == 0L) return C.RESULT_END_OF_INPUT

        while (this.offset == chunk.size) {
            chunk = SpotifyNative.read(handle) ?: return C.RESULT_END_OF_INPUT
            this.offset = minOf(skipBytes, chunk.size)
            skipBytes -= this.offset
        }
        val count = minOf(length, chunk.size - this.offset, remaining.toInt())
        chunk.copyInto(buffer, offset, this.offset, this.offset + count)
        this.offset += count
        remaining -= count
        bytesTransferred(count)
        return count
    }

    override fun close() {
        if (handle != 0L) SpotifyNative.close(handle)
        handle = 0
        chunk = ByteArray(0)
        offset = 0
        if (uri != null) {
            uri = null
            transferEnded()
        }
    }

    private fun waveHeader(pcmLength: Int): ByteArray =
        ByteBuffer.allocate(HEADER_SIZE).order(ByteOrder.LITTLE_ENDIAN)
            .put("RIFF".encodeToByteArray()).putInt(pcmLength + 36)
            .put("WAVEfmt ".encodeToByteArray()).putInt(16)
            .putShort(1).putShort(2).putInt(SAMPLE_RATE).putInt(BYTES_PER_SECOND)
            .putShort(FRAME_SIZE.toShort()).putShort(16)
            .put("data".encodeToByteArray()).putInt(pcmLength).array()

    private companion object {
        const val HEADER_SIZE = 44
        const val SAMPLE_RATE = 44_100
        const val FRAME_SIZE = 4
        const val BYTES_PER_SECOND = SAMPLE_RATE * FRAME_SIZE
    }
}
