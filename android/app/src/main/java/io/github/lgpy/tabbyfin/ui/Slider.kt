package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.unit.dp

/**
 * A thin track with a round knob, dragged or tapped to a fraction from 0 to 1. The touch target
 * is a finger's 48 points high; the track itself is 4.
 */
@Composable
fun TrackSlider(
    fraction: Float,
    onChange: (Float) -> Unit,
    onFinish: (Float) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    label: String = "",
) {
    val look = look
    val value = fraction.coerceIn(0f, 1f)
    val change by rememberUpdatedState(onChange)
    val finish by rememberUpdatedState(onFinish)
    Canvas(
        modifier
            .fillMaxWidth()
            .height(48.dp)
            .semantics {
                contentDescription = label
                progressBarRangeInfo = ProgressBarRangeInfo(value, 0f..1f)
                if (enabled) {
                    setProgress { to ->
                        change(to.coerceIn(0f, 1f))
                        finish(to.coerceIn(0f, 1f))
                        true
                    }
                }
            }
            .pointerInput(enabled) {
                if (!enabled) return@pointerInput
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val width = size.width.coerceAtLeast(1).toFloat()
                    fun at(x: Float) = (x / width).coerceIn(0f, 1f)
                    var last = at(down.position.x)
                    change(last)
                    down.consume()
                    while (true) {
                        val event = awaitPointerEvent()
                        val moved = event.changes.firstOrNull { it.id == down.id } ?: break
                        last = at(moved.position.x)
                        if (!moved.pressed) {
                            change(last)
                            finish(last)
                            moved.consume()
                            break
                        }
                        change(last)
                        moved.consume()
                    }
                }
            },
    ) {
        val trackHeight = 4.dp.toPx()
        val cy = size.height / 2f
        val top = cy - trackHeight / 2f
        val radius = CornerRadius(trackHeight / 2f, trackHeight / 2f)
        val ink = if (enabled) look.brand else look.inkMuted
        drawRoundRect(look.track, Offset(0f, top), Size(size.width, trackHeight), radius)
        val filled = size.width * value
        drawRoundRect(ink, Offset(0f, top), Size(filled, trackHeight), radius)
        drawCircle(ink, radius = 7.dp.toPx(), center = Offset(filled, cy))
    }
}
