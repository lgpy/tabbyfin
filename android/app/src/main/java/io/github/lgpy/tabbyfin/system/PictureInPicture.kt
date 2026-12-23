package io.github.lgpy.tabbyfin.system

import android.app.PendingIntent
import android.app.PictureInPictureParams
import android.app.RemoteAction
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.graphics.Rect
import android.graphics.drawable.Icon
import android.os.Build
import android.util.Rational
import android.view.View
import androidx.activity.ComponentActivity
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import io.github.lgpy.tabbyfin.Accounts
import io.github.lgpy.tabbyfin.Playing
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Signed
import io.github.lgpy.tabbyfin.Standing
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.PlayerCommand
import io.github.lgpy.tabbyfin.bridge.Shape
import io.github.lgpy.tabbyfin.bridge.SystemState
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/**
 * Whether the player is showing in the system's picture-in-picture window. While it's true the
 * player page shows the video alone: the system draws the picture's buttons.
 */
val LocalInPicture = staticCompositionLocalOf { false }

/** The app's picture-in-picture, for the player's own button: LocalPictureInPicture.current.enter(). */
val LocalPictureInPicture = staticCompositionLocalOf<PictureInPicture> { error("no picture-in-picture here") }

/**
 * The system picture-in-picture of the playing video: offers it when a video plays so Android 12
 * and newer enter by themselves when the user leaves the app (and onUserLeaveHint before),
 * sets the aspect, source rect hint and the back, play/pause and forward buttons, pauses when
 * the user closes the picture, and closes it when playback ends.
 */
class PictureInPicture(
    private val activity: ComponentActivity,
    private val accounts: Accounts,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val active = MutableStateFlow(false)
    val inPicture: StateFlow<Boolean> = active

    private var playing: Playing? = null
    private var system: SystemState? = null
    private var watch: Job? = null
    private var closing = false
    private var applied: String? = null
    private var receiverOn = false

    private val buttons = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action != actionName()) return
            onButton(intent.getIntExtra(EXTRA_ACTION, -1))
        }
    }

    private val layout = View.OnLayoutChangeListener { _, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom ->
        if (right - left != oldRight - oldLeft || bottom - top != oldBottom - oldTop) applyParams()
    }

    fun start() {
        active.value = activity.isInPictureInPictureMode
        registerButtons()
        activity.window.decorView.addOnLayoutChangeListener(layout)
        scope.launch {
            accounts.standing.collect { standing ->
                watch?.cancel()
                val signed = (standing as? Standing.SignedIn)?.signed
                if (signed == null) {
                    update(null, null)
                    return@collect
                }
                watch = launch {
                    signed.playing.collect { playing ->
                        val state = if (playing == null) {
                            null
                        } else {
                            try {
                                signed.live.systemState()
                            } catch (_: BridgeException) {
                                system
                            }
                        }
                        update(playing, state)
                    }
                }
            }
        }
    }

    fun stop() {
        watch?.cancel()
        scope.cancel()
        activity.window.decorView.removeOnLayoutChangeListener(layout)
        unregisterButtons()
    }

    /** Asks the system to put the playing video in a picture now (the player's button). */
    fun enter() {
        val now = playing ?: return
        val state = system ?: return
        val aspect = state.pipAspect ?: return
        if (activity.isInPictureInPictureMode || !supportsPictureInPicture()) return
        try {
            activity.enterPictureInPictureMode(params(aspect, now, state))
        } catch (_: IllegalStateException) {
            // The device or the app's settings don't allow a picture.
        } catch (_: IllegalArgumentException) {
            // As above: the picture just doesn't open.
        }
    }

    /** Leaving the app before Android 12, which enters by itself when the offer allows it. */
    fun onUserLeaveHint() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) return
        val now = playing ?: return
        if (system?.pipAspect != null && !now.state.paused) enter()
    }

    fun onModeChanged(inPicture: Boolean) {
        active.value = inPicture
        if (!inPicture) {
            // Closing the picture stops the activity before it comes out; opening the app again
            // resumes it first, which is how the two are told apart.
            val dismissed = !closing && !activity.lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)
            closing = false
            if (dismissed) {
                currentSigned()?.let { it.live.player(PlayerCommand.SetPaused(paused = true)) }
            }
        }
        applyParams()
    }

    private fun update(now: Playing?, state: SystemState?) {
        playing = now
        system = state
        if (now == null && activity.isInPictureInPictureMode) close()
        applyParams()
    }

    private fun close() {
        closing = true
        activity.moveTaskToBack(true)
    }

    private fun applyParams() {
        val now = playing
        val state = system
        val aspect = state?.pipAspect?.takeIf { now != null }
        val view = activity.window.decorView
        val key = "${aspect}|${now?.state?.paused}|${now?.state?.shape}|${state?.seekStep}|${view.width}x${view.height}"
        if (key == applied || !supportsPictureInPicture()) return
        applied = key
        try {
            activity.setPictureInPictureParams(params(aspect, now, state))
        } catch (_: IllegalStateException) {
            // As above: no picture parameters on this device.
        } catch (_: IllegalArgumentException) {
            // As above.
        }
    }

    private fun params(aspect: Float?, now: Playing?, state: SystemState?): PictureInPictureParams {
        val ratio = aspect?.coerceIn(MIN_ASPECT, MAX_ASPECT) ?: DEFAULT_ASPECT
        val builder = PictureInPictureParams.Builder()
            .setAspectRatio(Rational((ratio * 1000).roundToInt().coerceAtLeast(1), 1000))
            .setActions(actions(now, state))
        if (aspect != null && now != null) {
            sourceRect(ratio, now.state.shape)?.let { builder.setSourceRectHint(it) }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            builder.setAutoEnterEnabled(aspect != null && now != null && !now.state.paused)
            builder.setSeamlessResizeEnabled(false)
        }
        return builder.build()
    }

    private fun actions(now: Playing?, state: SystemState?): List<RemoteAction> {
        if (now == null || state?.pipAspect == null) return emptyList()
        val playLabel = activity.getString(
            if (now.state.paused) R.string.player_pip_play else R.string.player_pip_pause,
        )
        val playIcon = if (now.state.paused) android.R.drawable.ic_media_play else android.R.drawable.ic_media_pause
        return listOf(
            action(BUTTON_BACK, android.R.drawable.ic_media_rew, activity.getString(R.string.player_pip_back)),
            action(BUTTON_PLAY_PAUSE, playIcon, playLabel),
            action(BUTTON_FORWARD, android.R.drawable.ic_media_ff, activity.getString(R.string.player_pip_forward)),
        )
    }

    private fun action(code: Int, icon: Int, label: String): RemoteAction {
        val intent = Intent(actionName())
            .setPackage(activity.packageName)
            .putExtra(EXTRA_ACTION, code)
        val pending = PendingIntent.getBroadcast(
            activity,
            code,
            intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return RemoteAction(Icon.createWithResource(activity, icon), label, label, pending)
    }

    private fun onButton(code: Int) {
        val signed = currentSigned() ?: return
        when (code) {
            BUTTON_PLAY_PAUSE -> signed.live.player(PlayerCommand.TogglePause)
            BUTTON_BACK -> signed.live.player(PlayerCommand.SeekBy(-(system?.seekStep ?: DEFAULT_SEEK_STEP)))
            BUTTON_FORWARD -> signed.live.player(PlayerCommand.SeekBy(system?.seekStep ?: DEFAULT_SEEK_STEP))
        }
    }

    /** The video's bounds in window coordinates, for the transition into and out of the picture. */
    private fun sourceRect(ratio: Float, shape: Shape): Rect? {
        val view = activity.window.decorView
        val width = view.width
        val height = view.height
        if (width <= 0 || height <= 0 || ratio <= 0f) return null
        if (shape == Shape.FILL || shape == Shape.STRETCH) return Rect(0, 0, width, height)
        return if (ratio >= width.toFloat() / height) {
            val picture = (width / ratio).roundToInt().coerceIn(1, height)
            val top = (height - picture) / 2
            Rect(0, top, width, top + picture)
        } else {
            val picture = (height * ratio).roundToInt().coerceIn(1, width)
            val left = (width - picture) / 2
            Rect(left, 0, left + picture, height)
        }
    }

    private fun currentSigned(): Signed? = (accounts.standing.value as? Standing.SignedIn)?.signed

    private fun supportsPictureInPicture(): Boolean =
        activity.packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE)

    private fun registerButtons() {
        if (receiverOn) return
        receiverOn = true
        ContextCompat.registerReceiver(
            activity,
            buttons,
            IntentFilter(actionName()),
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
    }

    private fun unregisterButtons() {
        if (!receiverOn) return
        receiverOn = false
        try {
            activity.unregisterReceiver(buttons)
        } catch (_: IllegalArgumentException) {
            // It wasn't registered any more.
        }
    }

    private fun actionName(): String = "${activity.packageName}.PIP_ACTION"

    private companion object {
        const val EXTRA_ACTION = "action"
        const val BUTTON_PLAY_PAUSE = 0
        const val BUTTON_BACK = 1
        const val BUTTON_FORWARD = 2
        const val DEFAULT_ASPECT = 16f / 9f
        const val MIN_ASPECT = 1f / 2.39f
        const val MAX_ASPECT = 2.39f
        const val DEFAULT_SEEK_STEP = 10.0
    }
}
