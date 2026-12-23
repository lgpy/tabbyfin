package io.github.lgpy.tabbyfin.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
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
import androidx.compose.ui.layout.layout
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

/** The picture's band, how much of it fades into the page, and how much of that the words cover. */
private val BAND = 300.dp
private val FADE = 140.dp
private val OVERLAP = 50.dp

/** Lets what comes under the band start on its fade. */
private fun Modifier.overlapped() = layout { measurable, constraints ->
    val band = measurable.measure(constraints)
    layout(band.width, band.height - OVERLAP.roundToPx()) { band.place(0, 0) }
}

/** The band at a page's top: the item's picture, running up under the status bar. */
@Composable
fun HeroBand(card: Card, modifier: Modifier = Modifier) {
    val look = look
    Box(modifier.fillMaxWidth().height(BAND)) {
        Picture(card.backdrop ?: card.landscape, Modifier.fillMaxSize())
        // The status bar and the top row read over it.
        Box(
            Modifier.fillMaxWidth().height(110.dp)
                .background(Brush.verticalGradient(listOf(look.backdropTop.copy(alpha = 0.7f), Color.Transparent))),
        )
        Box(
            Modifier.fillMaxWidth().height(FADE).align(Alignment.BottomCenter)
                .background(Brush.verticalGradient(listOf(look.backdropTop.copy(alpha = 0f), look.backdropTop))),
        )
    }
}

/** An item's name as its own lettering, or written out. */
@Composable
fun HeroTitle(card: Card, modifier: Modifier = Modifier) {
    var lettering by remember(card.id) { mutableStateOf(card.logo != null) }
    if (lettering) {
        AsyncImage(
            card.logo,
            card.title,
            modifier.widthIn(max = 260.dp).height(84.dp).semantics { heading() },
            onError = { lettering = false },
            alignment = Alignment.BottomStart,
            contentScale = ContentScale.Fit,
        )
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

/**
 * The top of an item's page or of Home: the picture, the words overlapping its fade, then what
 * [content] adds, all at the page's sides.
 */
@Composable
fun Hero(card: Card, modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Column(modifier) {
        HeroBand(card, Modifier.overlapped())
        HeroWords(card, content = content)
    }
}

@Composable
private fun HeroWords(card: Card, modifier: Modifier = Modifier, lines: Int = 3, content: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier.fillMaxWidth().padding(horizontal = Side),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        HeroTitle(card)
        if (card.facts.isNotEmpty()) Text(card.facts.joinToString(" · "), color = look.inkMuted, style = Type.sm)
        card.overview?.let { Text(it, style = Type.base, maxLines = lines, overflow = TextOverflow.Ellipsis) }
        content()
    }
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
    Column(
        modifier.pointerInput(cards.size) {
            var dragged = 0f
            detectHorizontalDragGestures(
                onDragStart = { dragged = 0f },
                onDragEnd = { if (abs(dragged) > 48.dp.toPx()) show(if (dragged < 0) index + 1 else index - 1) },
            ) { _, by -> dragged += by }
        },
    ) {
        Crossfade(card, Modifier.overlapped(), animationSpec = tween(600), label = "hero") { HeroBand(it) }
        AnimatedContent(
            card,
            transitionSpec = { fadeIn(tween(400, 100)) togetherWith fadeOut(tween(200)) },
            contentAlignment = Alignment.BottomStart,
            label = "words",
        ) { shown ->
            HeroWords(shown) {
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                    PlayButton(shown, { if (shown.playable) onPlay(shown) else onOpen(shown) }, Modifier.weight(1f))
                    RoundButton(Icons.Info, stringResource(R.string.home_details), { onOpen(shown) }, size = 48.dp, iconSize = 24.dp)
                }
            }
        }
        if (cards.size > 1) {
            Row(Modifier.align(Alignment.CenterHorizontally)) {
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
    }
}
