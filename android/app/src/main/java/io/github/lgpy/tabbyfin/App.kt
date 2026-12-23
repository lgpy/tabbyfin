package io.github.lgpy.tabbyfin

import android.app.Application
import android.media.AudioManager
import android.os.Build
import io.github.lgpy.tabbyfin.bridge.AndroidBridge
import io.github.lgpy.tabbyfin.bridge.NdkContext
import io.github.lgpy.tabbyfin.bridge.Start
import io.github.lgpy.tabbyfin.bridge.deviceId
import io.github.lgpy.tabbyfin.bridge.start

/** Starts the Rust side with the process, and holds the one bridge to it. */
class TabbyfinApp : Application() {
    lateinit var bridge: AndroidBridge
        private set

    /** Who's signed in: it outlives the activity, so playback does too. */
    lateinit var accounts: Accounts
        private set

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
    }
}
