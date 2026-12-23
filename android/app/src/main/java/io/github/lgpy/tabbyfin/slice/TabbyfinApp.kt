package io.github.lgpy.tabbyfin.slice

import android.app.Application
import android.os.Build
import io.github.lgpy.tabbyfin.bridge.AndroidBridge
import io.github.lgpy.tabbyfin.bridge.NdkContext
import java.util.UUID

/**
 * Process-lifetime holder for the one AndroidBridge per process (the bindings
 * doc: "The bridge object the shell constructs one of per process").
 *
 * onCreate calls NdkContext.initOnce BEFORE the bridge can be constructed —
 * the ndk-context init contract (crates/android-bridge/src/store/android.rs).
 */
class TabbyfinApp : Application() {

    private var bridgeInstance: AndroidBridge? = null

    override fun onCreate() {
        super.onCreate()
        // Must precede any AndroidBridge construction (store/android.rs).
        NdkContext.initOnce(applicationContext)
    }

    /** The process-lifetime bridge, constructed on first access (after init). */
    val bridge: AndroidBridge
        get() {
            if (bridgeInstance == null) {
                bridgeInstance = AndroidBridge(deviceName(), deviceId())
            }
            return bridgeInstance!!
        }

    /** Null until first access — onDestroy must not construct just to cancel. */
    val bridgeOrNull: AndroidBridge?
        get() = bridgeInstance

    /** The device model, sent to the server in the authorization header. */
    private fun deviceName(): String = Build.MODEL

    /** A stored per-install UUID identifying this install to the server. */
    private fun deviceId(): String {
        val prefs = getSharedPreferences("tabbyfin_slice", MODE_PRIVATE)
        prefs.getString("device_id", null)?.let { return it }
        val id = UUID.randomUUID().toString()
        prefs.edit().putString("device_id", id).apply()
        return id
    }
}
