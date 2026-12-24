package io.github.lgpy.tabbyfin.ui

import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.draw.BlurredEdgeTreatment
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.blur
import androidx.compose.ui.unit.Dp
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import coil3.compose.AsyncImage
import coil3.imageLoader
import coil3.request.ImageRequest
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.Card
import kotlin.math.abs
import kotlinx.coroutines.delay

/** How long each item leads Home. */
private const val TURN = 10_000L
private const val TURN_STEP = 50L

/** How much of a hero's picture fades into the page, and how far the words come up over a narrow one. */
private val FADE = 140.dp
private val OVERLAP = 60.dp

/** The room the bars of a phone's turning hero take at its end. */
private val BARS = 124.dp

/** How wide the words over a wide picture get, and where the veil behind them has cleared. */
private val WORDS = 520.dp
private val VEIL = 780.dp

/**
 * The top of a page: its picture running up under the status bar, and [words]. A phone has them
 * under the picture, over its fade; with a tablet's room they're on it, over a veil at its start.
 */
@Composable
fun HeroFrame(
    picture: @Composable (Modifier) -> Unit,
    modifier: Modifier = Modifier,
    height: Dp = heroHeight,
    words: @Composable ColumnScope.() -> Unit,
) {
    val look = look
    val wide = wide
    Box(modifier.fillMaxWidth()) {
        Box(Modifier.fillMaxWidth().height(height)) {
            picture(if (tv) Modifier.align(Alignment.TopEnd).width(720.dp).fillMaxHeight().runsOut() else Modifier.fillMaxSize().fadesOut(FADE))
            // A television's picture runs out into the page by itself.
            if (tv) return@Box
            if (wide) {
                val veil = look.backdropTop.copy(alpha = if (tv) 1f else 0.9f)
                Box(
                    Modifier.width(VEIL).fillMaxHeight().fadesOut(FADE)
                        .background(Brush.horizontalGradient(0f to veil, 0.46f to veil, 1f to veil.copy(alpha = 0f))),
                )
            }
            // The status bar and the top row read over it.
            Box(
                Modifier.fillMaxWidth().height(110.dp)
                    .background(Brush.verticalGradient(listOf(look.backdropTop.copy(alpha = 0.7f), Color.Transparent))),
            )
        }
        Column(
            if (wide) {
                Modifier
                    .padding(start = Side)
                    .widthIn(max = WORDS)
                    .heightIn(min = height)
                    .padding(top = if (tv) 36.dp else 84.dp, bottom = 12.dp)
            } else {
                Modifier.fillMaxWidth().padding(top = height - OVERLAP).padding(horizontal = Side)
            },
            verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.Bottom),
            content = words,
        )
    }
}

/** What a hero's main button takes of its row: what's left on a phone, its own width on a tablet. */
@Composable
fun RowScope.heroAction(): Modifier = if (wide) Modifier.widthIn(min = 200.dp, max = 340.dp) else Modifier.weight(1f)

/** An item's name as its own lettering, or written out. */
@Composable
fun HeroTitle(card: Card, modifier: Modifier = Modifier) {
    var lettering by remember(card.id) { mutableStateOf(card.logo != null) }
    if (lettering) {
        val room = Modifier.widthIn(max = 260.dp).height(84.dp)
        Box(modifier) {
            // White lettering shows on a light page by the shade around it.
            if (!look.dark) {
                AsyncImage(
                    card.logo,
                    null,
                    room.blur(5.dp, BlurredEdgeTreatment.Unbounded).alpha(0.55f),
                    alignment = Alignment.BottomStart,
                    contentScale = ContentScale.Fit,
                    colorFilter = ColorFilter.tint(look.ink),
                )
            }
            AsyncImage(
                card.logo,
                card.title,
                room.semantics { heading() },
                onError = { lettering = false },
                alignment = Alignment.BottomStart,
                contentScale = ContentScale.Fit,
            )
        }
    } else {
        Text(
            card.title,
            modifier.semantics { heading() },
            style = Type.title,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun ColumnScope.HeroWords(card: Card, content: @Composable ColumnScope.() -> Unit) {
    // On a phone the turns' bars are beside its last line.
    HeroTitle(card, if (wide) Modifier else Modifier.padding(end = BARS))
    if (card.facts.isNotEmpty()) Text(card.facts.joinToString(" · "), color = look.inkMuted, style = Type.sm)
    card.overview?.let { Text(it, style = Type.base, maxLines = 3, overflow = TextOverflow.Ellipsis) }
    content()
}

/** Play, or Resume with what's left; how far it's been watched is the button's own fill. */
@Composable
fun PlayButton(card: Card, onPlay: () -> Unit, modifier: Modifier = Modifier) {
    val resumes = card.resumeMs != null
    Button(
        stringResource(if (resumes) R.string.item_resume else R.string.item_play),
        onPlay,
        modifier,
        icon = Icons.PlayArrow,
        note = card.left.takeIf { resumes },
        progress = card.progress.takeIf { resumes },
    )
}

/** Home's hero: up to five items taking turns, which a swipe or a bar changes too. */
@Composable
fun TurningHero(cards: List<Card>, onPlay: (Card) -> Unit, onOpen: (Card) -> Unit, modifier: Modifier = Modifier) {
    var index by rememberSaveable { mutableIntStateOf(0) }
    var turned by remember { mutableFloatStateOf(0f) }
    val card = cards.getOrNull(index) ?: cards.first()
    val turns = cards.size > 1 && animated()
    val still = look.still
    fun show(next: Int) {
        index = next.mod(cards.size)
        turned = 0f
    }
    val context = LocalContext.current
    LaunchedEffect(cards) {
        // A turn never waits on its picture.
        for (url in cards.flatMap { listOfNotNull(it.backdrop, it.logo) }) {
            context.imageLoader.enqueue(ImageRequest.Builder(context).data(url).build())
        }
    }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(index, turns, cards.size) {
        if (turns) lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            while (turned < 1) {
                delay(TURN_STEP)
                turned += TURN_STEP / TURN.toFloat()
            }
            show(index + 1)
        }
    }
    val bars = @Composable { place: Modifier ->
        Row(place) {
            cards.forEachIndexed { i, item ->
                val name = stringResource(R.string.home_hero_show, item.title)
                Box(
                    Modifier
                        .clickable(role = Role.Button) { show(i) }
                        .semantics { contentDescription = name }
                        .heightIn(min = 40.dp)
                        .padding(horizontal = 4.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    val ground = if (look.dark) Color.White.copy(alpha = 0.59f) else look.inkMuted.copy(alpha = 0.5f)
                    val chosen = i == index
                    Box(Modifier.size(if (chosen) 44.dp else 10.dp, 5.dp).clip(CircleShape).background(if (chosen) look.track else ground)) {
                        if (chosen) Box(Modifier.fillMaxWidth(if (turns) turned.coerceIn(0f, 1f) else 1f).height(5.dp).background(look.brand))
                    }
                }
            }
        }
    }
    val roomy = wide
    Column(
        modifier.pointerInput(cards.size) {
            var dragged = 0f
            detectHorizontalDragGestures(
                onDragStart = { dragged = 0f },
                onDragEnd = { if (abs(dragged) > 48.dp.toPx()) show(if (dragged < 0) index + 1 else index - 1) },
            ) { _, by -> dragged += by }
        },
    ) {
        Box { HeroFrame({ fill ->
            Crossfade(card, fill, animationSpec = tween(if (still) 0 else Motion.CROSSFADE), label = "hero") {
                Picture(it.backdrop ?: it.landscape, Modifier.fillMaxSize())
            }
        }) {
            AnimatedContent(
                card,
                transitionSpec = {
                    if (still) {
                        EnterTransition.None togetherWith ExitTransition.None
                    } else {
                        fadeIn(tween(Motion.WORDS_IN, Motion.WORDS_OUT, Motion.EaseOut)) togetherWith
                            fadeOut(tween(Motion.WORDS_OUT, easing = Motion.EaseOut))
                    }
                },
                contentAlignment = Alignment.BottomStart,
                label = "words",
            ) { shown ->
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    HeroWords(shown) {
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                            PlayButton(shown, { if (shown.playable) onPlay(shown) else onOpen(shown) }, heroAction())
                            RoundButton(Icons.Info, stringResource(R.string.home_details), { onOpen(shown) }, size = 48.dp, iconSize = 24.dp)
                        }
                    }
                }
            }
        }
            // A phone has them where the picture ends, across from the title.
            if (cards.size > 1 && !roomy) bars(Modifier.align(Alignment.TopEnd).padding(top = heroHeight - 32.dp, end = Side - 4.dp))
        }
        if (cards.size > 1 && roomy) bars(Modifier.align(Alignment.CenterHorizontally))
    }
}
