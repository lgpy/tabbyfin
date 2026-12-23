package io.github.lgpy.tabbyfin

import android.app.Application
import android.media.AudioManager
import android.os.Build
import io.github.lgpy.tabbyfin.bridge.AndroidBridge
import io.github.lgpy.tabbyfin.bridge.NdkContext
import io.github.lgpy.tabbyfin.bridge.Start
import io.github.lgpy.tabbyfin.bridge.deviceId
import io.github.lgpy.tabbyfin.bridge.start
import io.github.lgpy.tabbyfin.system.PlaybackService
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

/** Starts the Rust side with the process, and holds the one bridge to it. */
class TabbyfinApp : Application() {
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
