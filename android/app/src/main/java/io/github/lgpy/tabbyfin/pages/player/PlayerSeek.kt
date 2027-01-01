package io.github.lgpy.tabbyfin.pages.player

import android.os.SystemClock
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Signed
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.PlayerState
import io.github.lgpy.tabbyfin.bridge.TrickplaySlot
import io.github.lgpy.tabbyfin.ui.OverVideo
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.VideoShapes
import kotlin.math.abs
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest

/** A screen reader's steps along the seek bar: a hundredth of the film each. */
private const val STEPS = 99

/** How long the film takes to get where it was sent, at most: until then it's taken to be there. */
private const val LANDS_MS = 2_000L

/**
 * The seek bar: buffered and played parts, chapter marks and its thumb. Dragging scrubs, the bar
 * following the finger, and seeks when it's released; a tap seeks there too.
 */
@Composable
fun PlayerSeekBar(
    state: PlayerState,
    shownMs: Long,
    onScrub: (Long?) -> Unit,
    onSeek: (Long) -> Unit,
    onShowControls: () -> Unit,
    modifier: Modifier = Modifier,
    /** The remote is on it. */
    focused: Boolean = false,
) {
    val duration = state.durationMs?.toLong()
    val durationState by rememberUpdatedState(duration)
    val scrubState by rememberUpdatedState(onScrub)
    val seekState by rememberUpdatedState(onSeek)
    val showState by rememberUpdatedState(onShowControls)
    val label = stringResource(R.string.player_seek)
    val at by rememberUpdatedState(shownMs)
    // What a screen reader says of it. It says each change, so it's told once a minute, and when it
    // moved the film itself.
    var told by remember(state.item.id) { mutableLongStateOf(shownMs) }
    var sentAt by remember(state.item.id) { mutableLongStateOf(0L) }
    LaunchedEffect(shownMs / 60_000, state.paused) {
        if (SystemClock.uptimeMillis() - sentAt > LANDS_MS) told = at
    }
    Canvas(
        modifier
            .fillMaxWidth()
            .height(48.dp)
            .semantics {
                contentDescription = label
                if (duration == null || duration <= 0) return@semantics
                val here = told.coerceIn(0L, duration)
                stateDescription = timestamp(here) + " / " + timestamp(duration)
                progressBarRangeInfo = ProgressBarRangeInfo(here.toFloat(), 0f..duration.toFloat(), STEPS)
                setProgress { to ->
                    val moved = SystemClock.uptimeMillis()
                    // A step is from where the film is by now, not from what was last said.
                    val by = to.toLong() - here
                    val step = duration / (STEPS + 1)
                    val from = if (moved - sentAt > LANDS_MS && abs(by) <= step + 1_000) at else here
                    told = (from + by).coerceIn(0L, duration)
                    sentAt = moved
                    seekState(told)
                    true
                }
            }
            .pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val dur = durationState
                    if (dur == null || dur <= 0) {
                        while (true) {
                            val event = awaitPointerEvent()
                            if (event.changes.none { it.pressed }) break
                        }
                        return@awaitEachGesture
                    }
                    val w = size.width.toFloat().coerceAtLeast(1f)
                    fun at(x: Float): Long =
                        ((x.coerceIn(0f, w) / w) * dur).toLong().coerceIn(0L, dur)
                    var value = at(down.position.x)
                    showState()
                    scrubState(value)
                    down.consume()
                    while (true) {
                        val event = awaitPointerEvent()
                        val change = event.changes.firstOrNull { it.id == down.id }
                            ?: event.changes.firstOrNull()
                            ?: break
                        if (!change.pressed) {
                            val final = at(change.position.x)
                            scrubState(null)
                            seekState(final)
                            break
                        }
                        val next = at(change.position.x)
                        if (next != value) {
                            value = next
                            scrubState(next)
                        }
                        change.consume()
                    }
                }
            },
    ) {
        val dur = duration ?: return@Canvas
        if (dur <= 0) return@Canvas
        val trackH = 6.dp.toPx()
        val y = size.height / 2f
        val radius = CornerRadius(trackH / 2f)
        drawRoundRect(
            color = OverVideo.SeekTrack,
            topLeft = Offset(0f, y - trackH / 2f),
            size = Size(size.width, trackH),
            cornerRadius = radius,
        )
        val buffered = state.bufferedMs?.toLong()
        if (buffered != null && buffered > 0) {
            val bf = (buffered.toFloat() / dur.toFloat()).coerceIn(0f, 1f)
            drawRoundRect(
                color = OverVideo.Buffered,
                topLeft = Offset(0f, y - trackH / 2f),
                size = Size(size.width * bf, trackH),
                cornerRadius = radius,
            )
        }
        val played = (shownMs.toFloat() / dur.toFloat()).coerceIn(0f, 1f)
        if (played > 0f) {
            drawRoundRect(
                color = OverVideo.Brand,
                topLeft = Offset(0f, y - trackH / 2f),
                size = Size(size.width * played, trackH),
                cornerRadius = radius,
            )
        }
        val tick = 4.dp.toPx()
        for (chapter in state.chapters) {
            val start = chapter.startMs.toLong()
            if (start > 0 && start < dur) {
                val x = (start.toFloat() / dur.toFloat()) * size.width
                drawLine(
                    color = OverVideo.Mark,
                    start = Offset(x, y - tick),
                    end = Offset(x, y + tick),
                    strokeWidth = 2.dp.toPx(),
                    cap = StrokeCap.Round,
                )
            }
        }
        if (focused) {
            drawCircle(
                color = OverVideo.Foreground,
                radius = 13.dp.toPx(),
                center = Offset(size.width * played, y),
                style = Stroke(3.dp.toPx()),
            )
        }
        drawCircle(
            color = OverVideo.Foreground,
            radius = 7.dp.toPx(),
            center = Offset(size.width * played, y),
        )
    }
}

/** The time while dragging and the trickplay thumbnail fetched for it, over the picture. */
@Composable
fun SeekPreview(
    signed: Signed,
    state: PlayerState,
    fromMs: Long,
    toMs: Long,
    modifier: Modifier = Modifier,
) {
    val info = state.trickplay
    val targetState = rememberUpdatedState(toMs)
    val slot by produceState<TrickplaySlot?>(null, signed, info, state.item.id, state.source) {
        value = null
        if (info == null) return@produceState
        snapshotFlow { targetState.value }.collectLatest { ms ->
            delay(60)
            value = try {
                signed.live.trickplaySlot(ms.toULong())
            } catch (_: BridgeException) {
                null
            }
        }
    }
    val cache = remember(state.item.id, state.source, info?.width, info?.height) { TrickplayCache() }
    DisposableEffect(cache) {
        onDispose { cache.clear() }
    }
    val tile by produceState<ImageBitmap?>(null, signed, cache, slot) {
        val at = slot
        value = if (at == null) null else cache.tile(signed, at)
    }
    val aspect = info?.let {
        val h = it.height.coerceAtLeast(1u).toFloat()
        it.width.toFloat() / h
    }?.takeIf { it > 0f } ?: (16f / 9f)

    Box(modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            val bitmap = tile
            if (bitmap != null) {
                Image(
                    bitmap = bitmap,
                    contentDescription = null,
                    contentScale = ContentScale.Fit,
                    modifier = Modifier
                        .width(192.dp)
                        .aspectRatio(aspect)
                        .clip(VideoShapes.preview)
                        .border(1.dp, OverVideo.Mark, VideoShapes.preview),
                )
            }
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                modifier = Modifier
                    .clip(Shapes.card)
                    .background(OverVideo.Surface)
                    .padding(horizontal = 16.dp, vertical = 8.dp),
            ) {
                Text(timestamp(toMs), style = Type.xl, color = OverVideo.Foreground)
                val delta = toMs - fromMs
                val sign = if (delta < 0) "−" else "+"
                Text(
                    sign + timestamp(abs(delta)),
                    color = OverVideo.MutedForeground,
                    style = Type.sm,
                )
            }
        }
    }
}
