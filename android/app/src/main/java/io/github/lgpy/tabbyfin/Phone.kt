package io.github.lgpy.tabbyfin

import android.content.Context
import android.database.ContentObserver
import android.media.AudioManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.wifi.WifiManager
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import io.github.lgpy.tabbyfin.bridge.DownloadsNotice
import io.github.lgpy.tabbyfin.bridge.Phone
import io.github.lgpy.tabbyfin.bridge.networkChanged
import io.github.lgpy.tabbyfin.bridge.systemVolumeChanged
import kotlin.math.roundToInt

/** What the engine asks of the phone, and what the phone tells it. */
class PhoneServices(private val context: Context) : Phone {
    private val audio = context.getSystemService(AudioManager::class.java)
    private val multicast by lazy {
        context.applicationContext.getSystemService(WifiManager::class.java)
            .createMulticastLock("tabbyfin-cast")
            .apply { setReferenceCounted(false) }
    }

    /** The media volume, in percent. */
    fun volume(): Double {
        val most = audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC)
        return 100.0 * audio.getStreamVolume(AudioManager.STREAM_MUSIC) / most
    }

    /** Tells the engine of the volume and the network from now on. */
    fun watch() {
        var told = volume()
        val changes = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) {
                val now = volume()
                if (now != told) systemVolumeChanged(now)
                told = now
            }
        }
        context.contentResolver.registerContentObserver(Settings.System.CONTENT_URI, true, changes)

        val network = object : ConnectivityManager.NetworkCallback() {
            override fun onCapabilitiesChanged(network: Network, now: NetworkCapabilities) =
                networkChanged(now.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED))

            override fun onLost(network: Network) = networkChanged(false)
        }
        context.getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(network)
    }

    override fun setSystemVolume(percent: Double) {
        val most = audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC)
        val step = (percent / 100 * most).roundToInt().coerceIn(0, most)
        audio.setStreamVolume(AudioManager.STREAM_MUSIC, step, 0)
    }

    override fun downloadsNotice(notice: DownloadsNotice?) {
        if (notice == null) {
            DownloadService.hide(context)
        } else {
            val progress = notice.progress?.let { (it * 1000f).roundToInt() } ?: -1
            DownloadService.show(context, notice.title, notice.text, progress)
        }
    }

    override fun multicastLock(held: Boolean) {
        if (held) multicast.acquire() else if (multicast.isHeld) multicast.release()
    }
}
