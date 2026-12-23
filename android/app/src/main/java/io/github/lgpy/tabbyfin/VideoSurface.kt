package io.github.lgpy.tabbyfin

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.annotation.Keep
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.AndroidView

/**
 * The surface the player draws into. Rust (`crates/player/src/android.rs`) and `Media3Bridge`
 * call it by these names, on any thread; [Video] puts it on a page. Everything runs on the main
 * thread, in the order it was asked for: a player's hide and the next one's show can come back
 * to back.
 */
@Keep
object VideoSurface : SurfaceHolder.Callback {
    // Media3Bridge's numbers.
    const val ASPECT_FIT = 0
    const val ASPECT_FILL = 1
    const val ASPECT_STRETCH = 2
    const val ASPECT_WIDESCREEN = 3
    const val ASPECT_STANDARD = 4

    private val main = Handler(Looper.getMainLooper())
    private var view: SurfaceView? = null
    private var player = false

    /** The video's size as it's shown, 0 until it's known; mpv never says, and fits it itself. */
    private var width by mutableIntStateOf(0)
    private var height by mutableIntStateOf(0)
    private var mode by mutableIntStateOf(ASPECT_FIT)

    /** A player starts: it gets the surface now if there is one, or when there is. */
    @JvmStatic
    fun show(@Suppress("UNUSED_PARAMETER") context: Context) = onMain {
        forget()
        player = true
        val holder = view?.holder
        if (holder != null && holder.surface.isValid) {
            nativeSurface(holder.surface)
            nativeSurfaceSize(holder.surfaceFrame.width(), holder.surfaceFrame.height())
        }
    }

    /** The player the surface was shown for ended. */
    @JvmStatic
    fun hide() = onMain {
        forget()
        player = false
    }

    @JvmStatic
    fun setVideoSize(width: Int, height: Int) = onMain {
        this.width = width
        this.height = height
        buffer()
    }

    @JvmStatic
    fun setAspectMode(mode: Int) = onMain {
        this.mode = mode
        buffer()
    }

    /** The surface exists, or (null) is going away: the player stops drawing before this returns. */
    @JvmStatic
    private external fun nativeSurface(surface: Surface?)

    /** The surface's size now: mpv has to be told, or its picture is squashed into the new shape. */
    @JvmStatic
    private external fun nativeSurfaceSize(width: Int, height: Int)

    override fun surfaceCreated(holder: SurfaceHolder) {
        if (player) nativeSurface(holder.surface)
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        if (player) nativeSurfaceSize(width, height)
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        if (player) nativeSurface(null)
    }

    /** The picture, as large as its shape allows. Whatever is drawn after it lies over it. */
    @Composable
    fun Video(modifier: Modifier = Modifier) {
        Box(modifier, contentAlignment = Alignment.Center) {
            val aspect = when (mode) {
                ASPECT_FIT -> if (height > 0) width / height.toFloat() else 0f
                ASPECT_WIDESCREEN -> 16f / 9
                ASPECT_STANDARD -> 4f / 3
                else -> 0f
            }
            AndroidView(
                factory = { context ->
                    SurfaceView(context).also {
                        it.holder.addCallback(this@VideoSurface)
                        view = it
                        buffer()
                    }
                },
                onRelease = { if (view === it) view = null },
                modifier = if (aspect > 0) Modifier.aspectRatio(aspect) else Modifier.fillMaxSize(),
            )
        }
    }

    private fun forget() {
        width = 0
        height = 0
        mode = ASPECT_FIT
        buffer()
    }

    /**
     * The buffer Media3 scales the picture into. The modes that stretch the picture keep it at
     * the video's own size, so the stretching is the compositor's; at the view's size Media3
     * would fit the picture into it, with bars. The others keep it at the view's size.
     */
    private fun buffer() {
        val holder = view?.holder ?: return
        val stretches = mode == ASPECT_STRETCH || mode == ASPECT_WIDESCREEN || mode == ASPECT_STANDARD
        if (stretches && width > 0 && height > 0) holder.setFixedSize(width, height) else holder.setSizeFromLayout()
    }

    private fun onMain(block: () -> Unit) {
        main.post(block)
    }
}
