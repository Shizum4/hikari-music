// ExoDownloadService.kt

package com.mochyy.mochymusic.playback

import android.app.Notification
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import androidx.media3.common.util.NotificationUtil
import androidx.media3.common.util.Util
import androidx.media3.exoplayer.offline.Download
import androidx.media3.exoplayer.offline.DownloadManager
import androidx.media3.exoplayer.offline.DownloadNotificationHelper
import androidx.media3.exoplayer.offline.DownloadRequest
import androidx.media3.exoplayer.offline.DownloadService
import androidx.media3.exoplayer.scheduler.PlatformScheduler
import androidx.media3.exoplayer.scheduler.Scheduler
import com.mochyy.mochymusic.R
import dagger.hilt.android.AndroidEntryPoint
import javax.inject.Inject

@AndroidEntryPoint
class ExoDownloadService : DownloadService(
    NOTIFICATION_ID,
    1000L,
    CHANNEL_ID,
    R.string.downloading,
    0
) {
    @Inject
    lateinit var downloadUtil: DownloadUtil

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // adds wait in the util and go to the manager a chunk at a time, so a huge playlist can't flood it
        if (intent?.action == DownloadService.ACTION_ADD_DOWNLOAD) {
            val request = androidx.core.content.IntentCompat.getParcelableExtra(intent, DownloadService.KEY_DOWNLOAD_REQUEST, DownloadRequest::class.java)
            if (request != null) {
                downloadUtil.enqueueDownload(request, intent.getIntExtra(DownloadService.KEY_STOP_REASON, Download.STOP_REASON_NONE))
                // the service still starts the normal way, just without adding the song itself
                return super.onStartCommand(Intent(this, ExoDownloadService::class.java).setAction(DownloadService.ACTION_INIT), flags, startId)
            }
        }
        if (intent?.action == DownloadService.ACTION_REMOVE_DOWNLOAD) {
            intent.getStringExtra(DownloadService.KEY_CONTENT_ID)?.let { downloadUtil.cancelPending(it) }
        }
        if (intent?.action == REMOVE_ALL_PENDING_DOWNLOADS) {
            downloadUtil.cancelPending()
            downloadManager.currentDownloads.forEach { download ->
                downloadManager.removeDownload(download.request.id)
            }
        }
        return super.onStartCommand(intent, flags, startId)
    }

    // android 15 gives a download service six hours a day; when that runs out it has to stop at once or android ends the whole app with an error
    override fun onTimeout(startId: Int, fgsType: Int) {
        stopSelf()
    }

    override fun getDownloadManager() = downloadUtil.downloadManager

    override fun getScheduler(): Scheduler = PlatformScheduler(this, JOB_ID)

    // one steady notification for the whole run, the count of finished songs out of all of them, rather than one per song that restarts as each finishes
    override fun getForegroundNotification(
        downloads: MutableList<Download>,
        notMetRequirements: Int
    ): Notification {
        val run = downloadUtil.runSummary()
        val finished = run.done + run.failed
        val text = buildString {
            run.current?.let { append(it) }
            if (run.failed > 0) {
                if (isNotEmpty()) append(" · ")
                append(getString(R.string.download_run_failed, run.failed))
            }
        }
        return Notification.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.download)
            .setContentTitle(getString(R.string.download_run_title, finished, run.total))
            .setContentText(text.ifEmpty { null })
            .setProgress(run.total, finished.coerceAtMost(run.total), false)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setShowWhen(false)
            .addAction(
                Notification.Action.Builder(
                    Icon.createWithResource(this, R.drawable.close),
                    getString(android.R.string.cancel),
                    PendingIntent.getService(
                        this,
                        0,
                        Intent(this, ExoDownloadService::class.java).setAction(REMOVE_ALL_PENDING_DOWNLOADS),
                        PendingIntent.FLAG_IMMUTABLE
                    )
                ).build()
            )
            .build()
    }

    class TerminalStateNotificationHelper(
        private val context: Context,
        private val notificationHelper: DownloadNotificationHelper,
        private var nextNotificationId: Int,
    ) : DownloadManager.Listener {
        override fun onDownloadChanged(
            downloadManager: DownloadManager,
            download: Download,
            finalException: Exception?,
        ) {
            if (download.state == Download.STATE_FAILED) {
                val notification = notificationHelper.buildDownloadFailedNotification(
                    context,
                    R.drawable.error,
                    null,
                    Util.fromUtf8Bytes(download.request.data)
                )
                NotificationUtil.setNotification(context, nextNotificationId++, notification)
            }
        }
    }

    companion object {
        const val CHANNEL_ID = "download"
        const val NOTIFICATION_ID = 1
        const val JOB_ID = 1
        const val REMOVE_ALL_PENDING_DOWNLOADS = "REMOVE_ALL_PENDING_DOWNLOADS"
    }
}
