package io.github.lgpy.tabbyfin.pages.player

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.minimumInteractiveComponentSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.PlayerState
import io.github.lgpy.tabbyfin.bridge.Shape
import io.github.lgpy.tabbyfin.ui.CountdownPill
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.OverVideo
import io.github.lgpy.tabbyfin.ui.Picture
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.VideoButton
import io.github.lgpy.tabbyfin.ui.VideoCorners
import io.github.lgpy.tabbyfin.ui.VideoShapes
import io.github.lgpy.tabbyfin.pages.CastButton
import io.github.lgpy.tabbyfin.pages.PlayerMenu
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt

private val CLEAR = Color.Transparent

/** Swallows touches that land on a bar or card rather than the picture behind it. */
private fun Modifier.blockTouches(): Modifier = pointerInput(Unit) {
    awaitPointerEventScope {
        while (true) {
            awaitPointerEvent()
        }
    }
}

/** The title row over the picture: Back, the title and episode line, cast, the menus and lock. */
@Composable
fun PlayerTopBar(
    state: PlayerState,
    openMenu: PlayerMenu?,
    safe: PlayerSafeArea,
    onBack: () -> Unit,
    onSubtitles: () -> Unit,
    onAudio: () -> Unit,
    onChapters: () -> Unit,
    onQueue: () -> Unit,
    onAspect: () -> Unit,
    onLock: () -> Unit,
    onPicture: () -> Unit,
    onMore: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier
            .fillMaxWidth()
            .background(
                Brush.verticalGradient(
                    0f to OverVideo.Scrim,
                    0.65f to OverVideo.Scrim.copy(alpha = 0.35f),
                    1f to CLEAR,
                ),
            )
            .blockTouches()
            .padding(
                start = safe.side + 12.dp,
                end = safe.side + 12.dp,
                top = safe.top + 12.dp,
                bottom = 32.dp,
            ),
    ) {
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            val actionsMax = (maxWidth * 0.5f).coerceIn(48.dp, 360.dp)
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                VideoButton(
                    Icons.ArrowBack,
                    stringResource(R.string.shell_back),
                    onBack,
                    size = 44.dp,
                    iconSize = 24.dp,
                )
                Column(Modifier.weight(1f).padding(horizontal = 4.dp)) {
                    Text(
                        state.title,
                        color = OverVideo.Foreground,
                        style = Type.lg,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    val aside = state.aside
                    if (!aside.isNullOrEmpty()) {
                        Text(
                            aside,
                            color = OverVideo.MutedForeground,
                            style = Type.sm,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                CastButton()
                Row(
                    Modifier
                        .widthIn(max = actionsMax)
                        .horizontalScroll(rememberScrollState()),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    if (state.subtitleTracks.size > 1) {
                        VideoButton(
                            Icons.Subtitles,
                            stringResource(R.string.player_subtitles),
                            onSubtitles,
                            on = openMenu == PlayerMenu.Subtitles,
                            size = 44.dp,
                            iconSize = 22.dp,
                        )
                    }
                    if (state.audioTracks.size > 1) {
                        VideoButton(
                            Icons.Audiotrack,
                            stringResource(R.string.player_audio),
                            onAudio,
                            on = openMenu == PlayerMenu.Audio,
                            size = 44.dp,
                            iconSize = 22.dp,
                        )
                    }
                    if (state.chapters.size >= 2) {
                        VideoButton(
                            Icons.ViewList,
                            stringResource(R.string.player_chapters),
                            onChapters,
                            on = openMenu == PlayerMenu.Chapters,
                            size = 44.dp,
                            iconSize = 22.dp,
                        )
                    }
                    VideoButton(
                        Icons.QueueMusic,
                        stringResource(R.string.player_queue),
                        onQueue,
                        on = openMenu == PlayerMenu.Queue,
                        size = 44.dp,
                        iconSize = 22.dp,
                    )
                    VideoButton(
                        Icons.AspectRatio,
                        stringResource(R.string.player_aspect),
                        onAspect,
                        on = state.shape != Shape.FIT,
                        size = 44.dp,
                        iconSize = 22.dp,
                    )
                    VideoButton(
                        Icons.Lock,
                        stringResource(R.string.player_lock),
                        onLock,
                        size = 44.dp,
                        iconSize = 22.dp,
                    )
                    VideoButton(
                        Icons.PictureInPictureAlt,
                        stringResource(R.string.player_pip_enter),
                        onPicture,
                        size = 44.dp,
                        iconSize = 22.dp,
                    )
                    VideoButton(
                        Icons.MoreVert,
                        stringResource(R.string.item_more),
                        onMore,
                        on = openMenu == PlayerMenu.More,
                        size = 44.dp,
                        iconSize = 22.dp,
                    )
                }
            }
        }
    }
}

/** The little labels over the picture: speed, an aspect mode past Fit, and the top badges. */
@Composable
fun Badge(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        modifier
            .clip(VideoShapes.badge)
            .background(OverVideo.SurfaceSubtle)
            .padding(horizontal = 6.dp, vertical = 2.dp),
        color = OverVideo.Foreground,
        style = Type.xs,
        maxLines = 1,
    )
}

/** Play/pause on a soft disc, the seek skips beside it and previous/next further out. */
@Composable
fun PlayerMiddle(
    state: PlayerState,
    onPause: () -> Unit,
    onSkipBack: () -> Unit,
    onSkipForward: () -> Unit,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    modifier: Modifier = Modifier,
) {
    BoxWithConstraints(modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        val scale = (maxWidth.value / 488f).coerceIn(0.5f, 1f)
        val skipOffset = (112f * scale).dp
        val episodeOffset = (212f * scale).dp
        val step = state.seekStepSeconds
        val (backIcon, forwardIcon) = seekIcons(step)
        val playLabel = stringResource(if (state.paused) R.string.player_play else R.string.player_pause)
        Box(
            Modifier
                .size(72.dp)
                .clip(CircleShape)
                .background(OverVideo.SurfaceSubtle)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onPause,
                )
                .semantics { contentDescription = playLabel },
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                if (state.paused) Icons.PlayArrow else Icons.Pause,
                null,
                Modifier.size(32.dp),
                tint = OverVideo.Foreground,
            )
        }
        VideoButton(
            backIcon,
            stringResource(R.string.player_back_seconds, stepText(step)),
            onSkipBack,
            Modifier.offset(x = -skipOffset),
            size = 56.dp,
            iconSize = 28.dp,
        )
        VideoButton(
            forwardIcon,
            stringResource(R.string.player_forward_seconds, stepText(step)),
            onSkipForward,
            Modifier.offset(x = skipOffset),
            size = 56.dp,
            iconSize = 28.dp,
        )
        state.previousTip?.let { tip ->
            VideoButton(
                Icons.SkipPrevious,
                tip,
                onPrevious,
                Modifier.offset(x = -episodeOffset),
                size = 48.dp,
                iconSize = 28.dp,
            )
        }
        state.nextTip?.let { tip ->
            VideoButton(
                Icons.SkipNext,
                tip,
                onNext,
                Modifier.offset(x = episodeOffset),
                size = 48.dp,
                iconSize = 28.dp,
            )
        }
    }
}

/** The clock, speed and aspect badges, over the seek bar along the bottom. */
@Composable
fun PlayerBottom(
    state: PlayerState,
    positionMs: Long,
    shownMs: Long,
    showRemaining: Boolean,
    safe: PlayerSafeArea,
    onToggleRemaining: () -> Unit,
    onScrub: (Long?) -> Unit,
    onSeek: (Long) -> Unit,
    onShowControls: () -> Unit,
    onHeightChanged: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier
            .fillMaxWidth()
            .onSizeChanged { onHeightChanged(it.height) }
            .background(Brush.verticalGradient(0f to CLEAR, 1f to OverVideo.ScrimStrong))
            .blockTouches()
            .padding(
                start = safe.side + 12.dp,
                end = safe.side + 12.dp,
                top = 20.dp,
                bottom = safe.bottom + 12.dp,
            ),
    ) {
        Row(
            Modifier.fillMaxWidth().height(48.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Box(
                Modifier
                    .weight(1f)
                    .heightIn(min = 48.dp)
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Button,
                        onClick = onToggleRemaining,
                    ),
                contentAlignment = Alignment.CenterStart,
            ) {
                Text(
                    clockText(state, positionMs, showRemaining),
                    color = OverVideo.Foreground,
                    style = Type.sm,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (abs(state.speed - 1.0) > 1e-6) Badge(speedText(state.speed))
            if (state.shape != Shape.FIT) Badge(aspectText(state.shape))
        }
        PlayerSeekBar(state, shownMs, onScrub, onSeek, onShowControls)
    }
}

/** The skip, up-next and start-over prompts, anchored above the bottom bars whether they show. */
@Composable
fun PlayerPrompts(
    state: PlayerState,
    positionMs: Long,
    skippedNotice: io.github.lgpy.tabbyfin.bridge.Skip?,
    safe: PlayerSafeArea,
    onUndoSkip: () -> Unit,
    onSkip: () -> Unit,
    onNext: () -> Unit,
    onCancelNext: () -> Unit,
    onStartOver: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val skip = state.skip
    val next = state.next
    val nextLabel = state.nextLabel
    val resumed = state.resumedFromMs?.toLong()
    val hasNotice = skippedNotice != null
    val hasUpNext = state.showNext && next != null && nextLabel != null
    if (!hasNotice && skip == null && !hasUpNext && resumed == null) return
    Box(
        modifier
            .fillMaxSize()
            .padding(
                start = safe.side,
                end = safe.side,
                top = safe.top,
                bottom = safe.bottom,
            ),
    ) {
        Box(
            Modifier
                .align(Alignment.BottomEnd)
                .padding(end = 12.dp, bottom = 92.dp),
        ) {
            when {
                skippedNotice != null -> PromptCard {
                    Icon(Icons.Undo, null, Modifier.size(20.dp), tint = OverVideo.Foreground)
                    Text(
                        skippedNotice!!.skippedLabel,
                        color = OverVideo.Foreground,
                        style = Type.sm,
                        maxLines = 1,
                    )
                    CountdownPill(
                        stringResource(R.string.player_undo),
                        Icons.Undo,
                        null,
                        onUndoSkip,
                    )
                }
                skip != null -> {
                    val from = skip.fromMs.toLong()
                    val span = skip.toMs.toLong() - from
                    val progress = if (span > 0L) {
                        ((positionMs - from).toFloat() / span.toFloat()).coerceIn(0f, 1f)
                    } else {
                        1f
                    }
                    CountdownPill(skip.label, Icons.SkipNext, progress, onSkip)
                }
                hasUpNext -> UpNextCard(
                    state = state,
                    positionMs = positionMs,
                    nextLabel = nextLabel!!,
                    nextUrl = next?.landscape ?: next?.backdrop ?: next?.poster,
                    onNext = onNext,
                    onCancelNext = onCancelNext,
                )
                resumed != null -> PromptCard {
                    Icon(Icons.RestartAlt, null, Modifier.size(20.dp), tint = OverVideo.Brand)
                    Text(
                        stringResource(R.string.player_resumed_from, timestamp(resumed)),
                        color = OverVideo.Foreground,
                        style = Type.sm,
                    )
                    CountdownPill(
                        stringResource(R.string.player_start_over),
                        Icons.RestartAlt,
                        null,
                        onStartOver,
                    )
                }
            }
        }
    }
}

@Composable
private fun PromptCard(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    Row(
        modifier
            .clip(Shapes.card)
            .background(OverVideo.Surface)
            .border(1.dp, OverVideo.MenuBorder, Shapes.card)
            .blockTouches()
            .padding(8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        content()
    }
}

@Composable
private fun UpNextCard(
    state: PlayerState,
    positionMs: Long,
    nextLabel: String,
    nextUrl: String?,
    onNext: () -> Unit,
    onCancelNext: () -> Unit,
) {
    val duration = state.durationMs?.toLong()
    val from = state.upNextFromMs?.toLong()
    val progress = if (state.autoplays && duration != null && from != null) {
        val span = duration - from
        if (span > 0) ((positionMs - from).toFloat() / span.toFloat()).coerceIn(0f, 1f) else 1f
    } else {
        null
    }
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val cardWidth = maxWidth.coerceAtMost(440.dp)
        Row(
            Modifier
                .align(Alignment.CenterEnd)
                .width(cardWidth)
                .clip(Shapes.card)
                .background(OverVideo.Surface)
                .border(1.dp, OverVideo.MenuBorder, Shapes.card)
                .blockTouches()
                .padding(8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Picture(
                nextUrl,
                Modifier.size(72.dp, 41.dp).clip(VideoShapes.still),
            )
            Column(Modifier.weight(1f)) {
                Text(
                    stringResource(R.string.player_up_next),
                    color = OverVideo.MutedForeground,
                    style = Type.xs,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    nextLabel,
                    color = OverVideo.Foreground,
                    style = Type.base,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            CountdownPill(
                stringResource(R.string.player_play_now),
                Icons.PlayArrow,
                progress,
                onNext,
            )
            VideoButton(
                Icons.Close,
                stringResource(R.string.player_cancel),
                onCancelNext,
                size = 40.dp,
                iconSize = 20.dp,
            )
        }
    }
}

/** The volume or brightness pill while a vertical drag sets it. */
@Composable
fun PlayerDragFeedback(
    feedback: DragFeedback,
    safe: PlayerSafeArea,
    modifier: Modifier = Modifier,
) {
    val fraction: Float
    val icon: ImageVector
    when (feedback) {
        is DragFeedback.Volume -> {
            fraction = (feedback.percent / 100.0).toFloat().coerceIn(0f, 1f)
            icon = if (feedback.percent <= 0.0) Icons.VolumeOff else Icons.VolumeUp
        }
        is DragFeedback.Brightness -> {
            fraction = feedback.fraction.coerceIn(0f, 1f)
            icon = Icons.BrightnessMedium
        }
    }
    Box(
        modifier.fillMaxSize().padding(top = safe.top + 72.dp),
        contentAlignment = Alignment.TopCenter,
    ) {
        Row(
            Modifier
                .width(220.dp)
                .height(44.dp)
                .clip(VideoShapes.pill)
                .background(OverVideo.Surface)
                .padding(horizontal = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(icon, null, Modifier.size(22.dp), tint = OverVideo.Foreground)
            Canvas(Modifier.weight(1f).height(8.dp)) {
                val trackH = 6.dp.toPx()
                val y = size.height / 2f
                val radius = CornerRadius(trackH / 2f)
                drawRoundRect(
                    color = OverVideo.SeekTrack,
                    topLeft = Offset(0f, y - trackH / 2f),
                    size = Size(size.width, trackH),
                    cornerRadius = radius,
                )
                if (fraction > 0f) {
                    drawRoundRect(
                        color = OverVideo.Brand,
                        topLeft = Offset(0f, y - trackH / 2f),
                        size = Size(size.width * fraction, trackH),
                        cornerRadius = radius,
                    )
                }
            }
            Text(
                (fraction * 100f).roundToInt().toString(),
                color = OverVideo.Foreground,
                style = Type.sm,
            )
        }
    }
}

/** The ripple and the seconds skipped, where a double tap landed; fades after its moment. */
@Composable
fun SkipRippleLayer(
    ripple: SkipRipple?,
    modifier: Modifier = Modifier,
    onDone: (Long) -> Unit,
) {
    if (ripple == null) return
    val progress = remember(ripple.id) { Animatable(0f) }
    LaunchedEffect(ripple.id) {
        progress.snapTo(0f)
        progress.animateTo(1f, tween(650, easing = FastOutSlowInEasing))
        onDone(ripple.id)
    }
    BoxWithConstraints(modifier.fillMaxSize()) {
        val metrics = LocalDensity.current
        val width = constraints.maxWidth.toFloat()
        val height = constraints.maxHeight.toFloat()
        val marginX = with(metrics) { 60.dp.toPx() }
        val marginY = with(metrics) { 30.dp.toPx() }
        val cx = ripple.x.coerceIn(marginX, (width - marginX).coerceAtLeast(marginX))
        val cy = ripple.y.coerceIn(marginY, (height - marginY).coerceAtLeast(marginY))
        val p = progress.value
        val fade = if (p < 0.75f) 1f else ((1f - p) / 0.25f).coerceIn(0f, 1f)
        Canvas(Modifier.fillMaxSize()) {
            val small = 24.dp.toPx()
            val large = 72.dp.toPx()
            val radius = small + (large - small) * p
            drawCircle(
                color = OverVideo.Foreground.copy(alpha = 0.14f * fade),
                radius = radius,
                center = Offset(cx, cy),
            )
            drawCircle(
                color = OverVideo.Foreground.copy(alpha = 0.35f * fade),
                radius = radius,
                center = Offset(cx, cy),
                style = Stroke(2.dp.toPx()),
            )
        }
        val pillW = with(metrics) { 104.dp.toPx() }
        val pillH = with(metrics) { 44.dp.toPx() }
        val (backIcon, forwardIcon) = seekIcons(ripple.stepSeconds)
        Row(
            Modifier
                .offset {
                    IntOffset(
                        (cx - pillW / 2f).roundToInt(),
                        (cy - pillH / 2f).roundToInt(),
                    )
                }
                .graphicsLayer {
                    alpha = fade
                    scaleX = 0.9f + 0.1f * p
                    scaleY = 0.9f + 0.1f * p
                }
                .size(104.dp, 44.dp)
                .clip(CircleShape)
                .background(OverVideo.SurfaceSubtle)
                .padding(horizontal = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                if (ripple.back) backIcon else forwardIcon,
                null,
                Modifier.size(22.dp),
                tint = OverVideo.Foreground,
            )
            Text(
                (if (ripple.back) "−" else "+") + ripple.seconds.toString() + " s",
                color = OverVideo.Foreground,
                style = Type.sm,
                maxLines = 1,
            )
        }
    }
}

private fun seekIcons(step: Double): Pair<ImageVector, ImageVector> = when (step.roundToInt()) {
    5 -> Icons.Replay5 to Icons.Forward5
    10 -> Icons.Replay10 to Icons.Forward10
    30 -> Icons.Replay30 to Icons.Forward30
    else -> Icons.FastRewind to Icons.FastForward
}

private fun clockText(state: PlayerState, positionMs: Long, showRemaining: Boolean): String {
    val duration = state.durationMs?.toLong()
    val whole = if (duration != null) timestamp(duration) else "--:--"
    var time = if (duration != null && showRemaining) {
        "-" + timestamp((duration - positionMs).coerceAtLeast(0)) + " / " + whole
    } else {
        timestamp(positionMs) + " / " + whole
    }
    val chapter = state.currentChapter
    if (!chapter.isNullOrEmpty()) time = time + " · " + chapter
    return time
}

private fun speedText(speed: Double): String {
    val formatted = String.format(Locale.ROOT, "%.2f", speed)
        .trimEnd('0')
        .trimEnd('.')
    return formatted + "x"
}

@Composable
private fun aspectText(shape: Shape): String = when (shape) {
    Shape.FIT -> stringResource(R.string.player_aspect_fit)
    Shape.FILL -> stringResource(R.string.player_aspect_fill)
    Shape.STRETCH -> stringResource(R.string.player_aspect_stretch)
    Shape.WIDESCREEN -> "16:9"
    Shape.STANDARD -> "4:3"
}
