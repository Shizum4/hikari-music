
package io.github.shizum4.hikarimusic.android.profiles

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import timber.log.Timber
import java.io.File

object ProfilePhotos {
    private const val MAX_SIDE = 512

    private fun dir(context: Context) = File(context.filesDir, "profiles")

    suspend fun save(
        context: Context,
        uri: Uri,
        profileId: String,
    ): String? =
        withContext(Dispatchers.IO) {
            runCatching {
                val resolver = context.contentResolver
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
                var sample = 1
                while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= MAX_SIDE) sample *= 2
                val bitmap =
                    resolver.openInputStream(uri)?.use {
                        BitmapFactory.decodeStream(it, null, BitmapFactory.Options().apply { inSampleSize = sample })
                    } ?: error("unreadable image")
                val folder = dir(context).apply { mkdirs() }
                val target = File(folder, "$profileId-${System.currentTimeMillis()}.jpg")
                val temp = File(folder, target.name + ".tmp")
                temp.outputStream().use { check(bitmap.compress(Bitmap.CompressFormat.JPEG, 90, it)) }
                bitmap.recycle()
                check(temp.renameTo(target))
                target.absolutePath
            }.onFailure { Timber.w(it, "Profile photo not saved") }.getOrNull()
        }

    fun delete(
        context: Context,
        path: String,
    ) {
        val file = File(path)
        if (path.isNotEmpty() && file.parentFile?.canonicalPath == dir(context).canonicalPath) file.delete()
    }
}
