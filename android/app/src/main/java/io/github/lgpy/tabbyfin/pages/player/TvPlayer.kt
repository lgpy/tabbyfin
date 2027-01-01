package io.github.lgpy.tabbyfin.pages.player

import android.view.KeyEvent
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.nativeKeyCode
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.ui.Motion
import io.github.lgpy.tabbyfin.ui.unlessStill
import io.github.lgpy.tabbyfin.Playing
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Signed
import io.github.lgpy.tabbyfin.VideoSurface
import io.github.lgpy.tabbyfin.bridge.PlayerCommand
import io.github.lgpy.tabbyfin.bridge.Skip
import io.github.lgpy.tabbyfin.bridge.Subtitles
import io.github.lgpy.tabbyfin.pages.PlayerMenu
import io.github.lgpy.tabbyfin.pages.PlayerMenus
import io.github.lgpy.tabbyfin.system.LocalInPicture
import io.github.lgpy.tabbyfin.ui.Face
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Look
import io.github.lgpy.tabbyfin.ui.Mascot
import io.github.lgpy.tabbyfin.ui.OverVideo
import io.github.lgpy.tabbyfin.ui.Themed
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.VideoButton
import io.github.lgpy.tabbyfin.ui.timeToAct
import kotlinx.coroutines.delay

/** How far the remote's steps gather before the film goes there. */
private const val SETTLES = 700L

/** What plays on a television, with everything a remote's few keys can do. */
@Composable
fun TvPlayer(signed: Signed, now: Playing, subtitles: Subtitles) {
    val state = now.state
    var tick by remember { mutableIntStateOf(0) }
    LaunchedEffect(now) {
        while (true) {
            delay(250)
            tick++
        }
    }
    val positionMs = remember(now, tick) { now.position() }
    val duration = state.durationMs?.toLong()
    val safe = rememberPlayerSafeArea()

    var shown by remember { mutableStateOf(true) }
    var epoch by remember { mutableIntStateOf(0) }
    var menu by remember { mutableStateOf<PlayerMenu?>(null) }
    var scrub by remember { mutableStateOf<Long?>(null) }
    var from by remember { mutableLongStateOf(0L) }
    var bars by remember { mutableIntStateOf(0) }
    val film = remember { FocusRequester() }
    val seekBar = remember { FocusRequester() }

    fun tell(command: PlayerCommand) = signed.live.player(command)
    fun show() {
        shown = true
        epoch++
    }
    fun land() {
        scrub?.let { tell(PlayerCommand.SeekTo(it.toULong())) }
        scrub = null
    }
    /** Held down, a key goes further with each repeat. */
    fun step(way: Int, repeats: Int) {
        val end = duration ?: return
        if (scrub == null) from = positionMs
        val by = (state.seekStepSeconds * 1000 * (1 + repeats / 8)).toLong() * way
        scrub = ((scrub ?: positionMs) + by).coerceIn(0L, end)
        show()
    }

    var skipped by rememberSkipped(state) { tell(PlayerCommand.SeekTo(it)) }
    LaunchedEffect(state.item.id) {
        menu = null
        scrub = null
        show()
    }
    LaunchedEffect(scrub) {
        if (scrub != null) {
            delay(SETTLES)
            land()
        }
    }
    val stays = timeToAct(4_000)
    LaunchedEffect(shown, epoch, state.paused, menu, scrub, stays) {
        if (!shown || state.paused || menu != null || scrub != null) return@LaunchedEffect
        delay(stays)
        shown = false
    }
    LaunchedEffect(shown, menu) {
        if (menu == null) {
            // The bar has to be there before it can have the remote.
            repeat(10) {
                if (runCatching { (if (shown) seekBar else film).requestFocus() }.isSuccess) return@LaunchedEffect
                delay(30)
            }
        }
    }
    val inPicture = LocalInPicture.current
    BackHandler {
        when {
            scrub != null -> scrub = null
            state.showNext && !shown -> tell(PlayerCommand.CancelNext)
            shown && !state.paused -> shown = false
            else -> tell(PlayerCommand.Stop)
        }
    }
    Themed(Look.OverVideo) {
        Box(
            Modifier
                .fillMaxSize()
                .background(OverVideo.Backdrop)
                // The page is still there under the film.
                .focusProperties { onExit = { cancelFocusChange() } }
                .focusGroup()
                .onPreviewKeyEvent { event ->
                    if (event.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                    val repeats = event.nativeKeyEvent.repeatCount
                    when (event.key.nativeKeyCode) {
                        KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE, KeyEvent.KEYCODE_SPACE -> { tell(PlayerCommand.TogglePause); show(); true }
                        KeyEvent.KEYCODE_MEDIA_PLAY -> { tell(PlayerCommand.SetPaused(false)); true }
                        KeyEvent.KEYCODE_MEDIA_PAUSE -> { tell(PlayerCommand.SetPaused(true)); show(); true }
                        KeyEvent.KEYCODE_MEDIA_REWIND -> { step(-1, repeats); true }
                        KeyEvent.KEYCODE_MEDIA_FAST_FORWARD -> { step(1, repeats); true }
                        KeyEvent.KEYCODE_MEDIA_NEXT -> { if (state.canNext) tell(PlayerCommand.Next); true }
                        KeyEvent.KEYCODE_MEDIA_PREVIOUS -> { if (state.canPrevious) tell(PlayerCommand.Previous); true }
                        KeyEvent.KEYCODE_CAPTIONS -> { menu = PlayerMenu.Subtitles; true }
                        else -> {
                            if (shown) epoch++
                            false
                        }
                    }
                },
        ) {
            VideoSurface.Video(Modifier.fillMaxSize())
            PlayerSubtitles(
                subtitles = subtitles,
                color = state.subtitleColor,
                frame = state.subtitleFrame,
                scale = state.subtitleScale.toFloat(),
                position = state.subtitlePosition.toInt(),
                clearBottomPx = if (shown && !inPicture) bars else 0,
            )
            if (inPicture) return@Box
            // The film itself has the remote while its controls are away.
            Box(
                Modifier.fillMaxSize().focusRequester(film).onKeyEvent { event ->
                    if (event.type != KeyEventType.KeyDown) return@onKeyEvent false
                    when (event.key) {
                        Key.DirectionLeft -> { step(-1, event.nativeKeyEvent.repeatCount); true }
                        Key.DirectionRight -> { step(1, event.nativeKeyEvent.repeatCount); true }
                        Key.DirectionUp, Key.DirectionDown -> { show(); true }
                        Key.DirectionCenter, Key.Enter -> {
                            val skip = state.skip
                            val undo = skipped
                            when {
                                undo != null -> { skipped = null; tell(PlayerCommand.SeekTo(undo.fromMs)) }
                                skip != null -> tell(PlayerCommand.SeekTo(skip.toMs))
                                state.showNext -> tell(PlayerCommand.Next)
                                else -> { tell(PlayerCommand.TogglePause); show() }
                            }
                            true
                        }
                        else -> false
                    }
                }.focusable(),
            )
            if (state.loading) Mascot(Face.Loading, Modifier.align(Alignment.Center), 128.dp)
            AnimatedVisibility(
                shown,
                Modifier.align(Alignment.BottomCenter),
                enter = fadeIn(tween(Motion.QUICK, easing = Motion.EaseOut)).unlessStill(),
                exit = fadeOut(tween(Motion.SLIDE, easing = Motion.EaseOut)).unlessStill(),
            ) {
                Bars(
                    now, positionMs, scrub, menu, seekBar,
                    Modifier.onSizeChanged { bars = it.height },
                    onStep = ::step,
                    onPress = { if (scrub != null) land() else { tell(PlayerCommand.TogglePause); show() } },
                    tell = { tell(it); show() },
                    onMenu = { menu = it },
                )
            }
            PlayerPrompts(
                state = state,
                positionMs = positionMs,
                skippedNotice = skipped,
                safe = safe,
                onUndoSkip = { skipped?.let { tell(PlayerCommand.SeekTo(it.fromMs)) }; skipped = null },
                onSkip = { state.skip?.let { tell(PlayerCommand.SeekTo(it.toMs)) } },
                onNext = { tell(PlayerCommand.Next) },
                onCancelNext = { tell(PlayerCommand.CancelNext) },
                onStartOver = { tell(PlayerCommand.StartOver) },
                modifier = Modifier.padding(end = 36.dp, bottom = if (shown) 90.dp else 0.dp),
            )
            scrub?.let { SeekPreview(signed, state, from, it, Modifier.fillMaxSize()) }
            menu?.let { open ->
                PlayerMenus(open) {
                    menu = null
                    show()
                }
            }
        }
    }
}

/** What it is, where it's got to, and what can be done, along the bottom. */
@Composable
private fun Bars(
    now: Playing,
    positionMs: Long,
    scrub: Long?,
    menu: PlayerMenu?,
    seekBar: FocusRequester,
    modifier: Modifier,
    onStep: (Int, Int) -> Unit,
    onPress: () -> Unit,
    tell: (PlayerCommand) -> Unit,
    onMenu: (PlayerMenu) -> Unit,
) {
    val state = now.state
    var seeking by remember { mutableStateOf(false) }
    Column(
        modifier
            .fillMaxWidth()
            .background(Brush.verticalGradient(0f to Color.Transparent, 1f to OverVideo.ScrimStrong))
            .padding(start = 48.dp, end = 48.dp, top = 72.dp, bottom = 27.dp),
    ) {
        Text(state.title, color = OverVideo.Foreground, style = Type.xxl, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
        state.aside?.takeIf { it.isNotEmpty() }?.let {
            Text(it, color = OverVideo.MutedForeground, style = Type.sm, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Text(clockText(state, scrub ?: positionMs, false), Modifier.padding(top = 6.dp), color = OverVideo.Foreground, style = Type.sm)
        Box(
            Modifier
                .focusRequester(seekBar)
                .onFocusChanged { seeking = it.isFocused }
                .onKeyEvent { event ->
                    if (event.type != KeyEventType.KeyDown) return@onKeyEvent false
                    when (event.key) {
                        Key.DirectionLeft -> { onStep(-1, event.nativeKeyEvent.repeatCount); true }
                        Key.DirectionRight -> { onStep(1, event.nativeKeyEvent.repeatCount); true }
                        Key.DirectionCenter, Key.Enter -> { onPress(); true }
                        else -> false
                    }
                }
                .focusable(),
        ) { PlayerSeekBar(state, scrub ?: positionMs, {}, {}, {}, focused = seeking) }
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            val (back, forward) = seekIcons(state.seekStepSeconds)
            VideoButton(
                if (state.paused) Icons.PlayArrow else Icons.Pause,
                stringResource(if (state.paused) R.string.player_play else R.string.player_pause),
                { tell(PlayerCommand.TogglePause) },
            )
            VideoButton(back, stringResource(R.string.player_back_seconds, stepText(state.seekStepSeconds)), { tell(PlayerCommand.SeekBy(-state.seekStepSeconds)) })
            VideoButton(forward, stringResource(R.string.player_forward_seconds, stepText(state.seekStepSeconds)), { tell(PlayerCommand.SeekBy(state.seekStepSeconds)) })
            state.previousTip?.let { VideoButton(Icons.SkipPrevious, it, { tell(PlayerCommand.Previous) }) }
            state.nextTip?.let { VideoButton(Icons.SkipNext, it, { tell(PlayerCommand.Next) }) }
            Spacer(Modifier.weight(1f))
            if (state.subtitleTracks.size > 1) {
                VideoButton(Icons.Subtitles, stringResource(R.string.player_subtitles), { onMenu(PlayerMenu.Subtitles) }, on = menu == PlayerMenu.Subtitles)
            }
            if (state.audioTracks.size > 1) {
                VideoButton(Icons.Audiotrack, stringResource(R.string.player_audio), { onMenu(PlayerMenu.Audio) }, on = menu == PlayerMenu.Audio)
            }
            VideoButton(Icons.MoreHoriz, stringResource(R.string.item_more), { onMenu(PlayerMenu.More) }, on = menu == PlayerMenu.More)
        }
    }
}
