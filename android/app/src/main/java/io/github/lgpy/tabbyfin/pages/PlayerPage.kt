package io.github.lgpy.tabbyfin.pages

import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.lgpy.tabbyfin.ui.Motion
import io.github.lgpy.tabbyfin.ui.unlessStill
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.VideoSurface
import io.github.lgpy.tabbyfin.bridge.PlayerCommand
import io.github.lgpy.tabbyfin.bridge.Skip
import io.github.lgpy.tabbyfin.pages.player.DragFeedback
import io.github.lgpy.tabbyfin.pages.player.PlayerDragFeedback
import io.github.lgpy.tabbyfin.pages.player.PlayerBottom
import io.github.lgpy.tabbyfin.pages.player.PlayerGestureLayer
import io.github.lgpy.tabbyfin.pages.player.PlayerHoldFeedback
import io.github.lgpy.tabbyfin.pages.player.PlayerMiddle
import io.github.lgpy.tabbyfin.pages.player.PlayerPrompts
import io.github.lgpy.tabbyfin.pages.player.PlayerSubtitles
import io.github.lgpy.tabbyfin.pages.player.PlayerTopBar
import io.github.lgpy.tabbyfin.pages.player.PlayerTouch
import io.github.lgpy.tabbyfin.pages.player.SeekPreview
import io.github.lgpy.tabbyfin.pages.player.SkipRipple
import io.github.lgpy.tabbyfin.pages.player.SkipRippleLayer
import io.github.lgpy.tabbyfin.pages.player.Side
import io.github.lgpy.tabbyfin.pages.player.TapOutcome
import io.github.lgpy.tabbyfin.pages.player.rememberPlayerSafeArea
import io.github.lgpy.tabbyfin.pages.player.rememberPlayerWindow
import io.github.lgpy.tabbyfin.pages.player.TvPlayer
import io.github.lgpy.tabbyfin.pages.player.rememberSkipped
import io.github.lgpy.tabbyfin.system.LocalInPicture
import io.github.lgpy.tabbyfin.system.LocalPictureInPicture
import io.github.lgpy.tabbyfin.ui.Face
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Look
import io.github.lgpy.tabbyfin.ui.Mascot
import io.github.lgpy.tabbyfin.ui.OverVideo
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.timeToAct
import io.github.lgpy.tabbyfin.ui.Themed
import io.github.lgpy.tabbyfin.ui.tv
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

/** How fast it plays while a finger is held on it. */
private const val HELD_SPEED = 2.0

/** What plays, edge to edge, with its controls over it. */
@Composable
fun PlayerPage() {
    val signed = LocalSigned.current
    val playing by signed.playing.collectAsStateWithLifecycle()
    val subtitles by signed.subtitles.collectAsStateWithLifecycle()
    val now = playing ?: return
    val state = now.state
    val window = rememberPlayerWindow()
    val safe = rememberPlayerSafeArea()
    if (tv) return TvPlayer(signed, now, subtitles)
    val touch = remember { PlayerTouch() }

    var tick by remember { mutableIntStateOf(0) }
    LaunchedEffect(now) {
        while (true) {
            delay(250)
            tick++
        }
    }
    val positionMs = remember(now, tick) { now.position() }
    val durationMs = state.durationMs?.toLong()

    var controlsVisible by remember { mutableStateOf(true) }
    var controlsEpoch by remember { mutableIntStateOf(0) }
    var menu by remember { mutableStateOf<PlayerMenu?>(null) }
    val picture = LocalPictureInPicture.current
    val inPicture = LocalInPicture.current
    LaunchedEffect(inPicture) { if (inPicture) menu = null }
    var locked by remember { mutableStateOf(false) }
    var lockShown by remember { mutableStateOf(false) }
    var scrubMs by remember { mutableStateOf<Long?>(null) }
    var previewFrom by remember { mutableLongStateOf(0L) }
    var dragFeedback by remember { mutableStateOf<DragFeedback?>(null) }
    var ripple by remember { mutableStateOf<SkipRipple?>(null) }
    var nextRipple by remember { mutableLongStateOf(1L) }
    var showRemaining by remember(state.showRemainingTime) { mutableStateOf(state.showRemainingTime) }
    var controlsHeight by remember { mutableIntStateOf(0) }
    val fade = with(LocalDensity.current) { 20.dp.roundToPx() }
    val clock = with(LocalDensity.current) { 68.dp.roundToPx() }
    var skippedNotice by rememberSkipped(state) { signed.live.player(PlayerCommand.SeekTo(it)) }

    fun tell(command: PlayerCommand) = signed.live.player(command)
    fun showControls() {
        controlsVisible = true
        controlsEpoch++
    }

    LaunchedEffect(state.item.id) {
        menu = null
        locked = false
        lockShown = false
        scrubMs = null
        dragFeedback = null
        skippedNotice = null
        showControls()
    }

    // A side tap waits out the double-tap window before toggling the controls.
    LaunchedEffect(touch.pending?.token, touch.pressing) {
        val pending = touch.pending ?: return@LaunchedEffect
        if (touch.pressing) return@LaunchedEffect
        val wait = pending.at + 350L - SystemClock.uptimeMillis()
        if (wait > 0) delay(wait)
        if (!touch.pressing && touch.pending?.token == pending.token) {
            touch.consumePending(pending.token)
            controlsVisible = !pending.controlsBefore
            if (controlsVisible) controlsEpoch++
        }
    }

    // The controls hide after a few seconds unless paused, held by a menu or a drag.
    val stays = timeToAct(3_000)
    LaunchedEffect(controlsVisible, controlsEpoch, state.paused, menu, locked, scrubMs, dragFeedback, stays) {
        if (!controlsVisible || state.paused || menu != null || locked ||
            scrubMs != null || dragFeedback != null
        ) {
            return@LaunchedEffect
        }
        delay(stays)
        controlsVisible = false
    }

    // Held, it plays at twice the speed, then as before. It's seen to here as well: letting go as one
    // film ends and the next comes has nothing to slow down yet.
    var holding by remember { mutableStateOf(false) }
    val haptics = LocalHapticFeedback.current
    fun hold(on: Boolean) {
        if (on) {
            signed.heldFrom = state.speed
            signed.live.playerSetSpeed(HELD_SPEED)
            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
        } else {
            signed.heldFrom?.let { signed.live.playerSetSpeed(it) }
        }
        holding = on
    }
    LaunchedEffect(holding, state.speed, state.item.id) {
        val before = signed.heldFrom
        if (holding || before == null) return@LaunchedEffect
        if (state.speed == before) signed.heldFrom = null else signed.live.playerSetSpeed(before)
    }

    fun onTap(side: Side?, at: androidx.compose.ui.geometry.Offset, downTime: Long, upTime: Long) {
        when (val outcome = touch.onTap(side, at, downTime, upTime, controlsVisible)) {
            is TapOutcome.Controls -> {
                controlsVisible = outcome.visible
                if (outcome.visible) controlsEpoch++
            }
            is TapOutcome.Skip -> {
                val step = state.seekStepSeconds
                tell(PlayerCommand.SeekBy(if (outcome.side == Side.Back) -step else step))
                val seconds = (outcome.skips * step).roundToInt()
                ripple = SkipRipple(
                    id = nextRipple++,
                    x = at.x,
                    y = at.y,
                    back = outcome.side == Side.Back,
                    seconds = seconds,
                    stepSeconds = step,
                )
            }
            null -> {}
        }
    }

    val up = if (locked) lockShown else controlsVisible
    val toggleLabel = stringResource(if (up) R.string.player_hide_controls else R.string.player_show_controls)
    Themed(Look.OverVideo) {
        BackHandler {
            when {
                locked -> {
                    locked = false
                    lockShown = false
                    showControls()
                }
                menu != null -> menu = null
                else -> tell(PlayerCommand.Stop)
            }
        }
        Box(Modifier.fillMaxSize().background(OverVideo.Backdrop)) {
            VideoSurface.Video(Modifier.fillMaxSize())
            PlayerSubtitles(
                subtitles = subtitles,
                color = state.subtitleColor,
                frame = state.subtitleFrame,
                scale = state.subtitleScale.toFloat(),
                position = state.subtitlePosition.toInt(),
                // Just over the seek bar, beside the clock, or over that too when they're long.
                clearBottomPx = if (controlsVisible && !locked && !inPicture) controlsHeight - clock else 0,
                clearWidePx = if (controlsVisible && !locked && !inPicture) controlsHeight - fade else 0,
            )
            // The system draws the small window's buttons.
            if (inPicture) return@Box
            PlayerGestureLayer(
                durationMs = durationMs,
                positionMs = positionMs,
                volume = state.volume,
                brightness = window.brightness,
                shape = state.shape,
                locked = locked,
                leftInsetPx = safe.leftPx,
                rightInsetPx = safe.rightPx,
                topInsetPx = safe.topPx,
                bottomInsetPx = safe.bottomPx,
                touch = touch,
                onTap = { side, at, down, up -> onTap(side, at, down, up) },
                onLockedTap = { if (locked) lockShown = !lockShown },
                onSeekPreview = { to ->
                    if (to == null) {
                        scrubMs = null
                    } else {
                        if (scrubMs == null) previewFrom = positionMs
                        scrubMs = to
                    }
                },
                onSeek = { ms ->
                    scrubMs = null
                    tell(PlayerCommand.SeekTo(ms.toULong()))
                    showControls()
                },
                onVolume = { value -> tell(PlayerCommand.SetVolume(value)) },
                onBrightness = { value -> window.applyBrightness(value) },
                onDragFeedback = { dragFeedback = it },
                onShape = { shape -> tell(PlayerCommand.SetShape(shape)) },
                canHold = !state.paused && !state.loading && state.speed < HELD_SPEED,
                onHold = ::hold,
                onShowControls = { showControls() },
                // A screen reader has no other way to put the controls away and bring them back.
                modifier = Modifier.semantics {
                    contentDescription = toggleLabel
                    onClick {
                        when {
                            locked -> lockShown = !lockShown
                            controlsVisible -> controlsVisible = false
                            else -> showControls()
                        }
                        true
                    }
                },
            )
            if (state.loading) {
                Mascot(Face.Loading, Modifier.align(Alignment.Center), 128.dp)
            }
            AnimatedVisibility(
                visible = controlsVisible && !locked,
                modifier = Modifier.fillMaxSize(),
                enter = fadeIn(tween(Motion.QUICK, easing = Motion.EaseOut)).unlessStill(),
                exit = fadeOut(tween(Motion.SLIDE, easing = Motion.EaseOut)).unlessStill(),
            ) {
                Box(Modifier.fillMaxSize()) {
                    PlayerTopBar(
                        state = state,
                        safe = safe,
                        onBack = { tell(PlayerCommand.Stop) },
                        onSubtitles = { menu = PlayerMenu.Subtitles; showControls() },
                        onAudio = { menu = PlayerMenu.Audio; showControls() },
                        onChapters = { menu = PlayerMenu.Chapters; showControls() },
                        onQueue = { menu = PlayerMenu.Queue; showControls() },
                        onAspect = { signed.live.nextShape(); showControls() },
                        onLock = {
                            locked = true
                            lockShown = false
                            controlsVisible = false
                            menu = null
                        },
                        onPicture = { picture.enter() },
                        onMore = { menu = PlayerMenu.More; showControls() },
                        modifier = Modifier.align(Alignment.TopCenter),
                    )
                    PlayerMiddle(
                        state = state,
                        onPause = { tell(PlayerCommand.TogglePause); showControls() },
                        onSkipBack = {
                            tell(PlayerCommand.SeekBy(-state.seekStepSeconds))
                            showControls()
                        },
                        onSkipForward = {
                            tell(PlayerCommand.SeekBy(state.seekStepSeconds))
                            showControls()
                        },
                        onPrevious = { tell(PlayerCommand.Previous) },
                        onNext = { tell(PlayerCommand.Next) },
                    )
                    PlayerBottom(
                        state = state,
                        positionMs = positionMs,
                        shownMs = scrubMs ?: positionMs,
                        showRemaining = showRemaining,
                        safe = safe,
                        onToggleRemaining = { showRemaining = !showRemaining },
                        onScrub = { value ->
                            if (value == null) {
                                scrubMs = null
                            } else {
                                if (scrubMs == null) previewFrom = positionMs
                                scrubMs = value
                            }
                        },
                        onSeek = { ms ->
                            scrubMs = null
                            tell(PlayerCommand.SeekTo(ms.toULong()))
                            showControls()
                        },
                        onShowControls = { showControls() },
                        onHeightChanged = { controlsHeight = it },
                        modifier = Modifier.align(Alignment.BottomCenter),
                    )
                }
            }
            if (!locked) {
                PlayerPrompts(
                    state = state,
                    positionMs = positionMs,
                    skippedNotice = skippedNotice,
                    safe = safe,
                    onUndoSkip = {
                        val notice = skippedNotice
                        skippedNotice = null
                        if (notice != null) tell(PlayerCommand.SeekTo(notice.fromMs))
                    },
                    onSkip = {
                        state.skip?.let { skip ->
                            tell(PlayerCommand.SeekTo(skip.toMs))
                            showControls()
                        }
                    },
                    onNext = { tell(PlayerCommand.Next) },
                    onCancelNext = { tell(PlayerCommand.CancelNext) },
                    onStartOver = { tell(PlayerCommand.StartOver); showControls() },
                )
            }
            val scrubbed = scrubMs
            if (scrubbed != null) {
                SeekPreview(signed, state, previewFrom, scrubbed, Modifier.fillMaxSize())
            }
            dragFeedback?.let { PlayerDragFeedback(it, safe) }
            if (holding && state.speed == HELD_SPEED) PlayerHoldFeedback(state.speed, safe)
            SkipRippleLayer(ripple) { id -> if (ripple?.id == id) ripple = null }
            if (locked && lockShown) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    RoundButton(
                        Icons.LockOpen,
                        stringResource(R.string.player_unlock),
                        {
                            locked = false
                            lockShown = false
                            showControls()
                        },
                        size = 56.dp,
                        iconSize = 28.dp,
                    )
                }
            }
            menu?.let { open ->
                PlayerMenus(open) {
                    menu = null
                    showControls()
                }
            }
        }
    }
}
