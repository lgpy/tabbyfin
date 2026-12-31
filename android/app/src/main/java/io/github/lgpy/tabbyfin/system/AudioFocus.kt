package io.github.lgpy.tabbyfin.system

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import androidx.core.content.ContextCompat
import io.github.lgpy.tabbyfin.Playing
import io.github.lgpy.tabbyfin.bridge.PlayerEngine
import io.github.lgpy.tabbyfin.bridge.SystemState

/**
 * Audio focus and unplugged headphones for mpv, the engine that doesn't handle them itself:
 * Media3Bridge's ExoPlayer sets its audio attributes and takes focus and becoming-noisy itself.
 * While mpv plays through the phone's media stream this holds focus for it, pauses when another
 * app takes the sound (resuming when it was only lost for a while) and pauses when the
 * headphones go. The pauses go through the session so the pages and the server hear of them.
 */
internal class AudioFocus(
    context: Context,
    private val pause: () -> Unit,
    private val resume: () -> Unit,
) {
    private val context = context.applicationContext
    private val audio = this.context.getSystemService(AudioManager::class.java)
    private var current: Playing? = null
    private var held = false
    private var resumeOnGain = false
    private var pauseRequested = false
    private var pausedByFocus = false
    private var listening = false

    private val attributes = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_MEDIA)
        .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE)
        .build()

    private val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
        .setAudioAttributes(attributes)
        .setAcceptsDelayedFocusGain(false)
        .setWillPauseWhenDucked(false)
        .setOnAudioFocusChangeListener({ change -> onFocusChange(change) }, Handler(Looper.getMainLooper()))
        .build()

    private val unplugged = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action != AudioManager.ACTION_AUDIO_BECOMING_NOISY) return
            if (isActive()) pause()
            abandon()
            stopListening()
        }
    }

    fun update(playing: Playing?, system: SystemState?) {
        current = playing
        if (playing == null || system?.engine != PlayerEngine.MPV) {
            abandon()
            stopListening()
            return
        }
        if (isActive()) {
            // Playing again after a pause we made for a focus loss is the user taking over.
            if (pausedByFocus) {
                pausedByFocus = false
                resumeOnGain = false
                pauseRequested = false
            }
            listen()
            if (!held) requestFocus()
        } else if (pauseRequested && !pausedByFocus) {
            pausedByFocus = true
            pauseRequested = false
        } else if (!pausedByFocus) {
            abandon()
            stopListening()
        }
    }

    fun release() {
        abandon()
        stopListening()
        current = null
    }

    private fun isActive(): Boolean = current?.let { !it.state.paused && !it.state.loading } == true

    private fun requestFocus() {
        if (audio.requestAudioFocus(request) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
            held = true
            resumeOnGain = false
        } else {
            // Like ExoPlayer: without the sound, don't play over another app.
            pause()
        }
    }

    private fun onFocusChange(change: Int) {
        when (change) {
            AudioManager.AUDIOFOCUS_GAIN -> {
                if (held && resumeOnGain) {
                    resumeOnGain = false
                    if (current != null) resume()
                }
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT,
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK,
            -> {
                if (!held || !isActive()) return
                resumeOnGain = true
                pauseRequested = true
                pause()
            }
            AudioManager.AUDIOFOCUS_LOSS -> {
                if (isActive()) pause()
                abandon()
                stopListening()
            }
        }
    }

    private fun abandon() {
        if (held) {
            audio.abandonAudioFocusRequest(request)
            held = false
        }
        resumeOnGain = false
        pauseRequested = false
        pausedByFocus = false
    }

    private fun listen() {
        if (listening) return
        listening = true
        ContextCompat.registerReceiver(
            context,
            unplugged,
            IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
    }

    private fun stopListening() {
        if (!listening) return
        listening = false
        context.unregisterReceiver(unplugged)
    }
}
