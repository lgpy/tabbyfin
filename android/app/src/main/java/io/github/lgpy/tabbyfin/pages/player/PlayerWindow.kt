package io.github.lgpy.tabbyfin.pages.player

import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.foundation.layout.displayCutout
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.ActivityInfo
import android.os.Build
import android.provider.Settings
import android.view.View
import android.view.WindowManager
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat

/** The activity behind a context, through any wrappers. */
fun Context.findActivity(): Activity? {
    var current: Context = this
    while (current is ContextWrapper) {
        if (current is Activity) return current
        current = current.baseContext
    }
    return null
}

/** The controls' safe area: the larger side inset on both sides, and the top and bottom bars'. */
data class PlayerSafeArea(
    val side: Dp,
    val top: Dp,
    val bottom: Dp,
    val leftPx: Int,
    val rightPx: Int,
    val topPx: Int,
    val bottomPx: Int,
)

@Composable
fun rememberPlayerSafeArea(): PlayerSafeArea {
    val density = LocalDensity.current
    val direction = LocalLayoutDirection.current
    // The bars are hidden while it plays, and a menu that brings them back for a moment doesn't
    // move the controls. A window that shares the screen can't hide them.
    val context = LocalContext.current
    val shares = remember(context, LocalConfiguration.current) { context.findActivity()?.isInMultiWindowMode == true }
    val insets = if (shares) WindowInsets.safeDrawing else WindowInsets.displayCutout
    val left = insets.getLeft(density, direction)
    val right = insets.getRight(density, direction)
    val top = insets.getTop(density)
    val bottom = insets.getBottom(density)
    val sidePx = maxOf(left, right)
    return remember(density, sidePx, top, bottom, left, right) {
        with(density) {
            PlayerSafeArea(
                side = sidePx.toDp(),
                top = top.toDp(),
                bottom = bottom.toDp(),
                leftPx = left,
                rightPx = right,
                topPx = top,
                bottomPx = bottom,
            )
        }
    }
}

/**
 * The window while the player is open: the screen kept on, landscape either way up, the system
 * bars hidden until swiped in, the picture under the cutout and the window's brightness set by
 * the vertical drag. Leaving puts all of it back, as the egui app's watching window does.
 */
@Stable
class PlayerWindowState internal constructor(
    private val activity: Activity?,
    private val view: View?,
) {
    private var watching = false
    private var previousOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    private var previousCutout = 0

    var brightness by mutableFloatStateOf(readBrightness())
        private set

    private fun readBrightness(): Float {
        val host = activity ?: return 0.5f
        val own = host.window.attributes.screenBrightness
        if (own >= 0f) return own
        return try {
            Settings.System.getInt(host.contentResolver, Settings.System.SCREEN_BRIGHTNESS) / 255f
        } catch (_: Settings.SettingNotFoundException) {
            0.5f
        } catch (_: SecurityException) {
            0.5f
        }
    }

    fun start() {
        val activity = activity ?: return
        if (watching) return
        watching = true
        brightness = readBrightness()
        val window = activity.window
        previousOrientation = activity.requestedOrientation
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        val controller = WindowCompat.getInsetsController(window, view ?: window.decorView)
        controller.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        controller.hide(WindowInsetsCompat.Type.systemBars())
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val attributes = window.attributes
            previousCutout = attributes.layoutInDisplayCutoutMode
            attributes.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
            window.attributes = attributes
        }
    }

    fun stop() {
        if (!watching) return
        watching = false
        val activity = activity ?: return
        val window = activity.window
        window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        activity.requestedOrientation = previousOrientation
        val controller = WindowCompat.getInsetsController(window, view ?: window.decorView)
        controller.show(WindowInsetsCompat.Type.systemBars())
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val attributes = window.attributes
            attributes.layoutInDisplayCutoutMode = previousCutout
            window.attributes = attributes
        }
        val attributes = window.attributes
        attributes.screenBrightness = WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
        window.attributes = attributes
    }

    fun applyBrightness(value: Float) {
        val clamped = value.coerceIn(0.01f, 1f)
        brightness = clamped
        val window = activity?.window ?: return
        val attributes = window.attributes
        attributes.screenBrightness = clamped
        window.attributes = attributes
    }
}

@Composable
fun rememberPlayerWindow(): PlayerWindowState {
    val context = LocalContext.current
    val view = LocalView.current
    val activity = remember(context) { context.findActivity() }
    val state = remember(activity, view) { PlayerWindowState(activity, view) }
    DisposableEffect(state) {
        state.start()
        onDispose { state.stop() }
    }
    return state
}
