package io.github.lgpy.tabbyfin.pages.player

import android.os.SystemClock
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.bridge.Shape
import kotlin.math.abs
import kotlin.math.roundToInt

/** Which side of the picture a double tap seeks: back on the left third, forward on the right. */
enum class Side { Back, Forward }

/** The tap waiting out the double-tap window before it toggles the controls. */
data class PendingTap(
    val token: Long,
    val side: Side,
    val at: Long,
    val controlsBefore: Boolean,
)

sealed interface TapOutcome {
    data class Controls(val visible: Boolean) : TapOutcome
    data class Skip(val side: Side, val skips: Int) : TapOutcome
}

/** The touch screen's tap state, kept while the player is open. */
@Stable
class PlayerTouch {
    var pending by mutableStateOf<PendingTap?>(null)
        private set
    var pressing by mutableStateOf(false)
        private set

    private var streak: Streak? = null
    private var nextToken = 1L

    private data class Streak(val side: Side, val last: Long, val skips: Int)

    fun press() {
        pressing = true
    }

    fun release() {
        pressing = false
    }

    /** A new gesture took over: a pending side tap is no longer waiting to toggle. */
    fun cancelTap() {
        pending = null
    }

    fun consumePending(token: Long) {
        if (pending?.token == token) pending = null
    }

    fun onTap(
        side: Side?,
        at: Offset,
        downTime: Long,
        upTime: Long,
        controlsVisible: Boolean,
    ): TapOutcome? {
        val waiting = pending
        val double = side != null && waiting != null &&
            waiting.side == side && downTime - waiting.at <= DOUBLE_TAP_MS
        if (double) {
            val chosen = side!!
            pending = null
            streak = Streak(chosen, upTime, 1)
            return TapOutcome.Skip(chosen, 1)
        }
        if (side == null) {
            pending = null
            streak = null
            return TapOutcome.Controls(!controlsVisible)
        }
        if (waiting != null) {
            pending = null
            val visible = !waiting.controlsBefore
            streak = null
            pending = PendingTap(++nextToken, side, upTime, visible)
            return TapOutcome.Controls(visible)
        }
        val current = streak
        if (current != null && current.side == side && upTime - current.last < STREAK_MS) {
            val skips = current.skips + 1
            streak = current.copy(last = upTime, skips = skips)
            return TapOutcome.Skip(side, skips)
        }
        streak = null
        pending = PendingTap(++nextToken, side, upTime, controlsVisible)
        return null
    }

    private companion object {
        const val DOUBLE_TAP_MS = 350L
        const val STREAK_MS = 800L
    }
}

/** A tap's ripple where it landed, showing how far the skips in a row add up. */
data class SkipRipple(
    val id: Long,
    val x: Float,
    val y: Float,
    val back: Boolean,
    val seconds: Int,
    val stepSeconds: Double,
)

/** The volume or brightness pill while a vertical drag sets it. */
sealed interface DragFeedback {
    data class Volume(val percent: Double) : DragFeedback
    data class Brightness(val fraction: Float) : DragFeedback
}

private enum class DragKind { Seek, Volume, Brightness, Ignored }

private class Drag(
    val kind: DragKind,
    val fromMs: Long = 0L,
    val durationMs: Long = 0L,
    val fromLevel: Double = 0.0,
) {
    var valueMs: Long = fromMs
    var valueLevel: Double = fromLevel
}

private const val SEEK_ACROSS_SECONDS = 120.0
private const val LEVEL_ACROSS = 0.6f
private const val TAP_HOLD_MS = 800L

/** How long a finger stays still on the film before it plays faster. */
private const val HOLD_MS = 500L

/**
 * The video's touch surface: a tap shows or hides the controls, a double tap on the outer thirds
 * skips back or forward (further taps in a row skip again), a sideways drag seeks and an up or
 * down drag sets the brightness on the left half and the volume on the right, and pinching out
 * fills the screen while pinching in fits it. A finger held still plays faster until it's lifted
 * ([onHold]), if [canHold]. Touches starting in Android's own edge bands
 * belong to the system. A locked player only answers taps with the unlock control.
 */
@Composable
fun PlayerGestureLayer(
    durationMs: Long?,
    positionMs: Long,
    volume: Double,
    brightness: Float,
    shape: Shape,
    locked: Boolean,
    leftInsetPx: Int,
    rightInsetPx: Int,
    topInsetPx: Int,
    bottomInsetPx: Int,
    touch: PlayerTouch,
    onTap: (side: Side?, at: Offset, downTime: Long, upTime: Long) -> Unit,
    onLockedTap: () -> Unit,
    onSeekPreview: (Long?) -> Unit,
    onSeek: (Long) -> Unit,
    onVolume: (Double) -> Unit,
    onBrightness: (Float) -> Unit,
    onDragFeedback: (DragFeedback?) -> Unit,
    onShape: (Shape) -> Unit,
    canHold: Boolean,
    onHold: (Boolean) -> Unit,
    onShowControls: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val duration by rememberUpdatedState(durationMs)
    val position by rememberUpdatedState(positionMs)
    val level by rememberUpdatedState(volume)
    val screenBrightness by rememberUpdatedState(brightness)
    val currentShape by rememberUpdatedState(shape)
    val isLocked by rememberUpdatedState(locked)
    val tap by rememberUpdatedState(onTap)
    val lockedTap by rememberUpdatedState(onLockedTap)
    val seekPreview by rememberUpdatedState(onSeekPreview)
    val seek by rememberUpdatedState(onSeek)
    val setVolume by rememberUpdatedState(onVolume)
    val setBrightness by rememberUpdatedState(onBrightness)
    val feedback by rememberUpdatedState(onDragFeedback)
    val setShape by rememberUpdatedState(onShape)
    val holds by rememberUpdatedState(canHold)
    val hold by rememberUpdatedState(onHold)
    val showControls by rememberUpdatedState(onShowControls)

    Box(
        modifier
            .fillMaxSize()
            .pointerInput(Unit) {
                val slop = 12.dp.toPx()
                val edgeBand = 30.dp.toPx()
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val start = down.position
                    val width = size.width.toFloat().coerceAtLeast(1f)
                    val height = size.height.toFloat().coerceAtLeast(1f)
                    val leftEdge = maxOf(edgeBand, leftInsetPx.toFloat())
                    val rightEdge = maxOf(edgeBand, rightInsetPx.toFloat())
                    val topEdge = maxOf(edgeBand, topInsetPx.toFloat())
                    val bottomEdge = maxOf(edgeBand, bottomInsetPx.toFloat())
                    val edge = start.x < leftEdge || start.x > width - rightEdge ||
                        start.y < topEdge || start.y > height - bottomEdge
                    val downTime = down.uptimeMillis

                    if (isLocked) {
                        var moved = false
                        var multi = false
                        var up = false
                        while (true) {
                            val event = awaitPointerEvent()
                            if (event.changes.none { it.pressed }) {
                                up = true
                                break
                            }
                            if (event.changes.count { it.pressed } > 1) multi = true
                            val change = event.changes.firstOrNull { it.id == down.id } ?: event.changes.first()
                            if ((change.position - start).getDistance() > slop) moved = true
                        }
                        if (up && !edge && !moved && !multi) lockedTap()
                        return@awaitEachGesture
                    }

                    if (edge) {
                        while (true) {
                            val event = awaitPointerEvent()
                            if (event.changes.none { it.pressed }) break
                        }
                        return@awaitEachGesture
                    }

                    touch.press()
                    var drag: Drag? = null
                    var multi = false
                    var pinchStart = 0f
                    var pinched = false
                    var held = false
                    try {
                        while (true) {
                            val event = if (holds && !held && !multi && drag == null) {
                                val left = downTime + HOLD_MS - SystemClock.uptimeMillis()
                                withTimeoutOrNull(left.coerceAtLeast(1)) { awaitPointerEvent() }
                            } else {
                                awaitPointerEvent()
                            }
                            if (event == null) {
                                held = true
                                touch.cancelTap()
                                hold(true)
                                continue
                            }
                            val pressed = event.changes.filter { it.pressed }
                            if (pressed.size > 1) {
                                if (!multi) {
                                    multi = true
                                    drag = null
                                    if (held) hold(false)
                                    held = false
                                    touch.cancelTap()
                                    seekPreview(null)
                                    feedback(null)
                                }
                                val distance = (pressed[0].position - pressed[1].position).getDistance()
                                if (pinchStart <= 0f) {
                                    pinchStart = distance
                                } else if (distance > 0f && !pinched) {
                                    val ratio = distance / pinchStart
                                    if (ratio >= 1.2f && currentShape != Shape.FILL) {
                                        pinched = true
                                        setShape(Shape.FILL)
                                        showControls()
                                    } else if (ratio <= 0.8f && currentShape != Shape.FIT) {
                                        pinched = true
                                        setShape(Shape.FIT)
                                        showControls()
                                    }
                                }
                                event.changes.forEach { it.consume() }
                                continue
                            }
                            val main = event.changes.firstOrNull { it.id == down.id }
                                ?: event.changes.firstOrNull()
                                ?: break
                            if (multi) {
                                if (pressed.isEmpty()) break
                                event.changes.forEach { it.consume() }
                                continue
                            }
                            if (event.changes.none { it.pressed }) {
                                val upTime = main.uptimeMillis
                                touch.release()
                                val finished = drag
                                drag = null
                                when (finished?.kind) {
                                    DragKind.Seek -> {
                                        seek(finished.valueMs)
                                        seekPreview(null)
                                        showControls()
                                    }
                                    DragKind.Volume -> {
                                        setVolume(finished.valueLevel)
                                        feedback(null)
                                    }
                                    DragKind.Brightness -> feedback(null)
                                    DragKind.Ignored -> {}
                                    null -> if (!held && upTime - downTime <= TAP_HOLD_MS) {
                                        tap(sideOf(start.x, width), start, downTime, upTime)
                                    }
                                }
                                break
                            }
                            val moved = main.position - start
                            if (drag == null && !held && moved.getDistance() >= slop) {
                                touch.cancelTap()
                                drag = when {
                                    abs(moved.x) > abs(moved.y) -> {
                                        val dur = duration
                                        if (dur != null && dur > 0) {
                                            showControls()
                                            Drag(DragKind.Seek, position, dur)
                                        } else {
                                            Drag(DragKind.Ignored)
                                        }
                                    }
                                    start.x < width / 2f -> {
                                        val from = screenBrightness
                                        feedback(DragFeedback.Brightness(from))
                                        Drag(DragKind.Brightness, fromLevel = from.toDouble())
                                    }
                                    else -> {
                                        val from = level
                                        feedback(DragFeedback.Volume(from))
                                        Drag(DragKind.Volume, fromLevel = from)
                                    }
                                }
                            }
                            val current = drag
                            if (current != null) {
                                when (current.kind) {
                                    DragKind.Seek -> {
                                        val seconds = (moved.x / width) * SEEK_ACROSS_SECONDS
                                        val to = (current.fromMs + (seconds * 1000.0).toLong())
                                            .coerceIn(0L, current.durationMs)
                                        current.valueMs = to
                                        seekPreview(to)
                                    }
                                    DragKind.Volume -> {
                                        val to = (current.fromLevel + (-moved.y / (height * LEVEL_ACROSS)) * 100.0)
                                            .coerceIn(0.0, 100.0)
                                            .roundToInt()
                                            .toDouble()
                                        if (to != current.valueLevel) {
                                            current.valueLevel = to
                                            setVolume(to)
                                            feedback(DragFeedback.Volume(to))
                                        }
                                    }
                                    DragKind.Brightness -> {
                                        val to = (current.fromLevel.toFloat() - moved.y / (height * LEVEL_ACROSS))
                                            .coerceIn(0.01f, 1f)
                                        if (abs(to - current.valueLevel.toFloat()) >= 0.005f) {
                                            current.valueLevel = to.toDouble()
                                            setBrightness(to)
                                            feedback(DragFeedback.Brightness(to))
                                        }
                                    }
                                    DragKind.Ignored -> {}
                                }
                                main.consume()
                            }
                        }
                    } finally {
                        if (held) hold(false)
                        touch.release()
                        seekPreview(null)
                        feedback(null)
                    }
                }
            },
    )
}

private fun sideOf(x: Float, width: Float): Side? {
    val third = width / 3f
    return when {
        x < third -> Side.Back
        x > width - third -> Side.Forward
        else -> null
    }
}

