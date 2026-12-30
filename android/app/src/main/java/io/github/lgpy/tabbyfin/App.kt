package io.github.lgpy.tabbyfin

import android.app.Application
import android.media.AudioManager
import android.os.Build
import coil3.ImageLoader
import coil3.PlatformContext
import coil3.SingletonImageLoader
import coil3.disk.DiskCache
import io.github.lgpy.tabbyfin.bridge.AndroidBridge
import io.github.lgpy.tabbyfin.bridge.NdkContext
import io.github.lgpy.tabbyfin.bridge.Start
import io.github.lgpy.tabbyfin.bridge.deviceId
import io.github.lgpy.tabbyfin.bridge.imageCacheFolder
import io.github.lgpy.tabbyfin.bridge.start
import io.github.lgpy.tabbyfin.system.PlaybackService
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import okio.Path.Companion.toOkioPath

/** Starts the Rust side with the process, and holds the one bridge to it. */
class TabbyfinApp : Application(), SingletonImageLoader.Factory {
    /** Whether the app can be seen: its window, or the picture-in-picture. */
    var onScreen = false

    lateinit var bridge: AndroidBridge
        private set

    /** Who's signed in: it outlives the activity, so playback does too. */
    lateinit var accounts: Accounts
        private set

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var playback: Job? = null

    override fun onCreate() {
        super.onCreate()
        NdkContext.initOnce(this)
        forgetWatched()
        val phone = PhoneServices(this)
        val locales = resources.configuration.locales
        start(
            Start(
                filesDir = filesDir.path,
                externalDir = getExternalFilesDir(null)?.path,
                deviceName = Build.MODEL,
                languages = List(locales.size()) { locales[it].toLanguageTag() },
                volume = phone.volume(),
            ),
            phone,
        )
        phone.watch()
        bridge = AndroidBridge(Build.MODEL, deviceId())
        accounts = Accounts(this, bridge)
        watchPlayback()
    }

    /** Deletes what *Pick for me* kept, in the trial builds that had it: what was watched, and the Simkl sign-in. */
    private fun forgetWatched() {
        File(filesDir, "watched").deleteRecursively()
        val kept = getSharedPreferences("tabbyfin", MODE_PRIVATE)
        val old = kept.all.keys.filter { it.startsWith("simkl/") }
        if (old.isNotEmpty()) kept.edit().apply { old.forEach(::remove) }.apply()
    }

    /** Pictures are kept in the folder Settings measures and clears. */
    override fun newImageLoader(context: PlatformContext): ImageLoader =
        ImageLoader.Builder(context)
            .diskCache { DiskCache.Builder().directory(File(imageCacheFolder()).toOkioPath()).build() }
            .build()

    /**
     * The playback service lives exactly while something plays in a signed-in account: started
     * when playback begins, stopped when it ends, and stopped when the account leaves.
     */
    private fun watchPlayback() {
        scope.launch {
            accounts.standing.collect { standing ->
                playback?.cancel()
                PlaybackService.stop(this@TabbyfinApp)
                val signed = (standing as? Standing.SignedIn)?.signed ?: return@collect
                playback = launch {
                    var playing = false
                    signed.playing.collect { now ->
                        val on = now != null
                        if (on != playing) {
                            playing = on
                            if (on) PlaybackService.start(this@TabbyfinApp) else PlaybackService.stop(this@TabbyfinApp)
                        }
                    }
                }
            }
        }
    }
}
