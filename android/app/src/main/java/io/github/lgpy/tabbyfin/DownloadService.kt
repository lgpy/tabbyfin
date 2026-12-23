package io.github.lgpy.tabbyfin

import android.Manifest
import android.app.Activity
import android.app.Application
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.database.Cursor
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.IBinder
import android.os.PowerManager
import android.util.Log

/**
 * Keeps the process alive while the Rust side downloads files on its own threads, with the
 * downloads' progress in a notification. Nothing is downloaded here: Rust does that, and calls in
 * from a worker thread with [show] as it goes.
 *
 * The service is started once and updated after that, since starting a foreground service is
 * refused from the background on Android 12+; while it runs, its notification is only a
 * NotificationManager.notify away.
 */
class DownloadService : Service() {
    private lateinit var notifications: NotificationManager
    private var wakeLock: PowerManager.WakeLock? = null
    /** The service is in the foreground; a later start only updates the notification. */
    private var started = false

    /**
     * Shows the downloads' progress: the title and text of the notification, and [progress] from
     * 0 to 1000, or -1 for a bar of its own while the size isn't known. Called by the engine, on
     * any thread, up to about twice a second.
     */
    private fun update(title: String?, text: String?, progress: Int) {
        try {
            notifications.notify(ID, notification(title, text, progress))
        } catch (error: Exception) {
            Log.w(TAG, "downloads: no notification", error)
        }
    }

    private fun notification(title: String?, text: String?, progress: Int): Notification {
        // The activity is singleTask, so this brings the running app back instead of starting a
        // second one.
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val builder = Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(text)
            .setProgress(1000, progress.coerceAtLeast(0), progress < 0)
            // The downloads are the app's own work: the notification stays, and shows the
            // moment the service starts.
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setCategory(Notification.CATEGORY_PROGRESS)
            .setContentIntent(open)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
        }
        return builder.build()
    }

    override fun onCreate() {
        super.onCreate()
        notifications = getSystemService(NOTIFICATION_SERVICE) as NotificationManager
        notifications.createNotificationChannel(
            NotificationChannel(CHANNEL, getString(R.string.shell_downloads), NotificationManager.IMPORTANCE_LOW),
        )
        val power = getSystemService(POWER_SERVICE) as PowerManager
        wakeLock = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "tabbyfin:downloads").also { it.acquire() }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val title = intent?.getStringExtra(EXTRA_TITLE)
        val text = intent?.getStringExtra(EXTRA_TEXT)
        val progress = intent?.getIntExtra(EXTRA_PROGRESS, -1) ?: -1
        if (started) {
            update(title, text, progress)
        } else {
            try {
                // The type only reaches the system on API 29+.
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    startForeground(
                        ID,
                        notification(title, text, progress),
                        ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC,
                    )
                } else {
                    startForeground(ID, notification(title, text, progress))
                }
                started = true
                running = this
            } catch (error: Exception) {
                // ForegroundServiceStartNotAllowedException: the system refuses it from the
                // background. Stop rather than crash; the next show() tries again.
                Log.w(TAG, "downloads: no foreground service", error)
                stopSelf()
            }
            starting = false
            if (started && hideWhenStarted) {
                hideWhenStarted = false
                stopSelf()
            }
        }
        // Not sticky: what's being kept alive is Rust's threads, which the process's death takes
        // with it, so a restart would have nothing to do.
        return START_NOT_STICKY
    }

    /** API 35's limit on how long a dataSync service may run: stop rather than be killed. */
    override fun onTimeout(startId: Int, fgsType: Int) {
        stopSelf()
    }

    override fun onDestroy() {
        running = null
        started = false
        wakeLock?.let { if (it.isHeld) it.release() }
        wakeLock = null
        // The notification goes with the service.
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    companion object {
        private const val TAG = "tabbyfin"
        /** One notification at a time: the downloads that run are all this service's. */
        private const val ID = 1
        private const val CHANNEL = "downloads"
        private const val EXTRA_TITLE = "title"
        private const val EXTRA_TEXT = "text"
        private const val EXTRA_PROGRESS = "progress"

        /** The service while it runs: [show] updates it rather than starting it again. */
        @Volatile
        private var running: DownloadService? = null

        /**
         * Android 13+ shows no notification without POST_NOTIFICATIONS; the permission is asked
         * for once per process, so a download started from a fresh launch asks and later ones
         * don't.
         */
        @Volatile
        private var askedNotifications = false

        /**
         * Started and not yet in the foreground: a [hide] now waits for it to get there, since a
         * service started for the foreground that stops before calling startForeground takes the
         * app down on older Android versions (a download over in milliseconds).
         */
        @Volatile
        private var starting = false

        /** [hide] came while it was [starting]. */
        @Volatile
        private var hideWhenStarted = false

        @Volatile
        private var tracked: Application? = null

        /** The activity the notification permission is asked from, while one is in front. */
        private object Activities : Application.ActivityLifecycleCallbacks {
            @Volatile
            var resumed: Activity? = null

            override fun onActivityResumed(activity: Activity) {
                resumed = activity
            }

            override fun onActivityPaused(activity: Activity) {
                if (resumed === activity) resumed = null
            }

            override fun onActivityDestroyed(activity: Activity) {
                if (resumed === activity) resumed = null
            }

            override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) {}
            override fun onActivityStarted(activity: Activity) {}
            override fun onActivityStopped(activity: Activity) {}
            override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) {}
        }

        /** Follows the activities so the permission prompt has one to open from. */
        @JvmStatic
        fun track(context: Context?) {
            val app = context?.applicationContext as? Application ?: return
            synchronized(this) {
                if (tracked !== app) {
                    tracked?.unregisterActivityLifecycleCallbacks(Activities)
                    app.registerActivityLifecycleCallbacks(Activities)
                    tracked = app
                }
            }
        }

        /**
         * Shows the downloads' progress: the title and text of the notification, and [progress]
         * from 0 to 1000, or -1 for a bar of its own while the size isn't known. Called by Rust,
         * on any thread, up to about twice a second.
         */
        @JvmStatic
        fun show(context: Context, title: String, text: String, progress: Int) {
            track(context)
            askForNotifications(context)
            hideWhenStarted = false
            val service = running
            if (service != null) {
                service.update(title, text, progress)
                return
            }
            starting = true
            val app = context.applicationContext
            val intent = Intent(app, DownloadService::class.java)
                .putExtra(EXTRA_TITLE, title)
                .putExtra(EXTRA_TEXT, text)
                .putExtra(EXTRA_PROGRESS, progress)
            try {
                app.startForegroundService(intent)
            } catch (error: Exception) {
                // ForegroundServiceStartNotAllowedException, say: the app is in the background.
                // The downloads carry on, just without the notification.
                starting = false
                Log.w(TAG, "downloads: no foreground service", error)
            }
        }

        /**
         * The downloads are over: stops the service, and its notification goes with it. Safe when
         * it isn't running. Called by Rust, on any thread.
         */
        @JvmStatic
        fun hide(context: Context) {
            if (starting && running == null) {
                hideWhenStarted = true
                return
            }
            try {
                val app = context.applicationContext
                app.stopService(Intent(app, DownloadService::class.java))
            } catch (error: Exception) {
                Log.w(TAG, "downloads: can't stop the service", error)
            }
        }

        /**
         * Asks for POST_NOTIFICATIONS the first time a download needs the notification, rather
         * than at launch: nothing before downloads needs it.
         */
        private fun askForNotifications(context: Context) {
            if (askedNotifications || Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
                askedNotifications = true
                return
            }
            val activity = Activities.resumed ?: (context as? Activity) ?: return
            askedNotifications = true
            if (activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) {
                return
            }
            // The downloads come in from a worker thread; the prompt is the UI thread's.
            activity.runOnUiThread {
                activity.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
            }
        }
    }
}

/** Registers [DownloadService.track] before the first activity resumes. */
class DownloadTracker : ContentProvider() {
    override fun onCreate(): Boolean {
        DownloadService.track(context)
        return true
    }

    override fun query(
        uri: Uri,
        projection: Array<out String>?,
        selection: String?,
        selectionArgs: Array<out String>?,
        sortOrder: String?,
    ): Cursor? = null

    override fun getType(uri: Uri): String? = null
    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int = 0

    override fun update(
        uri: Uri,
        values: ContentValues?,
        selection: String?,
        selectionArgs: Array<out String>?,
    ): Int = 0
}
