package io.github.lgpy.tabbyfin

import android.app.Activity
import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsetsController
import android.widget.FrameLayout
import dev.rune.RuneActivity

/**
 * The app's one activity: Rune's host (`RuneActivity`, which builds the `RuneView` whose
 * init runs the Rust entry) with the player's video surface under it.
 *
 * Order matters, and is the whole design (docs/android.md): loading the library and calling
 * [nativeInitTabbyfin] happen *before* `super.onCreate` builds the RuneView, so by the time
 * the Rust entry loads the config, the config/downloads directories are set, `fonts.conf`
 * is written, and the player crate has its JavaVM and this activity. After `super`, the
 * RuneView is reparented over an empty host for the video's SurfaceView, as a media overlay
 * above it, with a translucent surface (and the app's window requests transparency too):
 * the player draws straight into its surface and the app's controls show over the picture.
 */
class MainActivity : RuneActivity() {

    companion object {
        const val VIDEO_HOST_TAG = "tabbyfin-video-host"

        /** The Wi-Fi multicast lock discovery holds; null until the first browse. */
        private var multicast: WifiManager.MulticastLock? = null

        /**
         * Takes the Wi-Fi multicast lock while the app browses for cast devices: without it
         * Android drops the multicast packets mDNS is made of, so no TV is ever found.
         * Called by Rust when discovery starts, and released when it ends.
         */
        @JvmStatic
        fun acquireMulticastLock(activity: Activity) {
            if (multicast == null) {
                val wifi = activity.applicationContext
                    .getSystemService(Context.WIFI_SERVICE) as? WifiManager ?: return
                multicast = wifi.createMulticastLock("tabbyfin-cast").apply {
                    // Counted: each signed-in session holds it once, and two overlap while an
                    // account is added or a session goes back online, so one letting go must
                    // not end the other's.
                    setReferenceCounted(true)
                }
            }
            multicast?.acquire()
        }

        /** Gives back one session's hold; the lock goes when no session is discovering any more. */
        @JvmStatic
        fun releaseMulticastLock(activity: Activity) {
            val lock = multicast
            if (lock != null && lock.isHeld) {
                lock.release()
            }
        }

        /**
         * The status and navigation bar icons: dark over the app's light theme, light over
         * the dark one. Called by Rust when the theme changes (`crates/app/src/android.rs`).
         * Platform APIs only (the Rune host, like this activity, is AndroidX-free): the
         * insets controller on API 30+, the legacy visibility flags below it.
         */
        @JvmStatic
        fun setLightSystemBars(activity: Activity, light: Boolean) {
            activity.runOnUiThread {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    val controller = activity.window.insetsController ?: return@runOnUiThread
                    var appearance = 0
                    if (light) {
                        appearance = appearance or
                            WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                            WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
                    }
                    controller.setSystemBarsAppearance(
                        appearance,
                        WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                            WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS,
                    )
                } else {
                    @Suppress("DEPRECATION")
                    val decor = activity.window.decorView
                    @Suppress("DEPRECATION") var flags = decor.systemUiVisibility
                    @Suppress("DEPRECATION")
                    val bits = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or
                        View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
                    @Suppress("DEPRECATION")
                    flags = if (light) flags or bits else flags and bits.inv()
                    @Suppress("DEPRECATION")
                    decor.systemUiVisibility = flags
                }
            }
        }
    }

    /** Hands Rust the app's directories before super builds the RuneView (see the class doc). */
    private external fun nativeInitTabbyfin(internal: String, external: String, cache: String)

    /** Whether an unmetered network (Wi-Fi, Ethernet) is there, for downloads over Wi-Fi only. */
    private external fun nativeUnmetered(unmetered: Boolean)

    /**
     * A volume key pressed while casting, `direction` 1 for up and -1 for down: the TV's
     * volume moves a step. Answers whether the app took the press, which is also whether
     * it is casting.
     */
    private external fun nativeCastVolume(direction: Int): Boolean

    private var connectivity: ConnectivityManager? = null
    private var networks: ConnectivityManager.NetworkCallback? = null
    /** Whether a volume key's press went to the TV, so its release goes there too. */
    private var castVolume = false

    override fun onCreate(savedInstanceState: Bundle?) {
        // Loading the library runs Rust's JNI_OnLoad: Rune's host natives (with the app
        // entry it runs at RuneView init) and this class's natives below.
        System.loadLibrary("tabbyfin")
        // Rust first, while the RuneView (and with it the app entry) does not exist yet:
        // the directories become TABBYFIN_CONFIG_DIR / TABBYFIN_DOWNLOADS_DIR inside Rust,
        // the property environment is applied, and the player crate gets this activity.
        val external = getExternalFilesDir(null)?.absolutePath ?: ""
        nativeInitTabbyfin(filesDir.absolutePath, external, cacheDir.absolutePath)
        super.onCreate(savedInstanceState)

        // The composition the other way round from a bare RuneActivity: an empty host under
        // the RuneView for the video's SurfaceView (VideoSurface), and the RuneView as a
        // media overlay above it with a translucent surface, so the video shows wherever
        // the app draws nothing and the RuneView still takes every touch.
        val view = runeView
        view.setZOrderMediaOverlay(true)
        view.setSurfaceTranslucent(true)
        val videoHost = FrameLayout(this).apply {
            tag = VIDEO_HOST_TAG
            isClickable = false
            isFocusable = false
        }
        val root = FrameLayout(this)
        (view.parent as? ViewGroup)?.removeView(view)
        root.addView(
            videoHost,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            ),
        )
        root.addView(
            view,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            ),
        )
        setContentView(root)
        VideoSurface.setHost(videoHost)
        view.requestFocus()

        // The network downloads may use: reported now, then as it changes (a phone that
        // drops Wi-Fi for mobile data mid-download).
        val manager = getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
        connectivity = manager
        nativeUnmetered(unmeteredNow(manager))
        val callback = object : ConnectivityManager.NetworkCallback() {
            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                nativeUnmetered(unmetered(caps))
            }

            override fun onLost(network: Network) {
                nativeUnmetered(false)
            }
        }
        networks = callback
        manager.registerDefaultNetworkCallback(callback)
    }

    /** Whether the network in use is unmetered now; no network counts as metered. */
    private fun unmeteredNow(manager: ConnectivityManager): Boolean {
        val network = manager.activeNetwork ?: return false
        return unmetered(manager.getNetworkCapabilities(network))
    }

    /** Whether `caps` is a network downloads may use when they're allowed only over Wi-Fi. */
    private fun unmetered(caps: NetworkCapabilities?): Boolean {
        if (caps == null) return false
        if (caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)) return true
        return Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
            caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_TEMPORARILY_NOT_METERED)
    }

    /**
     * The volume keys while casting: they move the TV's volume instead of the phone's, and
     * the casting player's volume bar follows what the TV reports. Otherwise Android's own
     * volume UI has them, as it does for every other app.
     */
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val keyCode = event.keyCode
        if (keyCode != KeyEvent.KEYCODE_VOLUME_UP && keyCode != KeyEvent.KEYCODE_VOLUME_DOWN) {
            return super.dispatchKeyEvent(event)
        }
        if (event.action == KeyEvent.ACTION_UP) {
            if (!castVolume) {
                return super.dispatchKeyEvent(event)
            }
            castVolume = false
            return true
        }
        if (event.action != KeyEvent.ACTION_DOWN) {
            return super.dispatchKeyEvent(event)
        }
        // Held keys arrive as repeated presses: each one is a step, as on the player's volume.
        castVolume = nativeCastVolume(if (keyCode == KeyEvent.KEYCODE_VOLUME_UP) 1 else -1)
        return castVolume || super.dispatchKeyEvent(event)
    }

    override fun onDestroy() {
        val callback = networks
        if (callback != null) {
            connectivity?.unregisterNetworkCallback(callback)
        }
        networks = null
        // No exit(0) as the GameActivity host needed: Rune's host tears its runtime down in
        // onDestroy and survives being recreated in this process, and an unconsumed Back
        // moves the task to the back instead of finishing, so the state lives on.
        super.onDestroy()
    }
}