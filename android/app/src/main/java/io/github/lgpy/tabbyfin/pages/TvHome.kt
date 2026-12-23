package io.github.lgpy.tabbyfin.pages

import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Route
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.HomePage
import io.github.lgpy.tabbyfin.pageEnd
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.CardShelf
import io.github.lgpy.tabbyfin.ui.HeroTitle
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.Picture
import io.github.lgpy.tabbyfin.ui.PlayButton
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import kotlinx.coroutines.delay

/** How long each item leads Home. */
private const val TURN = 10_000L

/** Lets a picture run out into the page at its start and its end. */
private fun Modifier.runsOut(): Modifier = graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
    .drawWithContent {
        drawContent()
        drawRect(
            Brush.horizontalGradient(0f to Color.Transparent, 0.2f to Color.Black.copy(alpha = 0.2f), 0.6f to Color.Black),
            blendMode = BlendMode.DstIn,
        )
        drawRect(Brush.verticalGradient(0.45f to Color.Black, 1f to Color.Transparent), blendMode = BlendMode.DstIn)
    }

/**
 * Home on a television. It opens on what leads, with Play under the remote; moving down into the
 * rows, the top gives its room up and says what the remote is on.
 */
@Composable
fun TvHome(page: HomePage, onMenu: (Card) -> Unit) {
    val navigator = LocalNavigator.current
    val play = rememberPlay()
    var turn by rememberSaveable { mutableIntStateOf(0) }
    var atTop by rememberSaveable { mutableStateOf(page.hero.isNotEmpty()) }
    var on by remember { mutableStateOf<Card?>(null) }
    var row by remember { mutableIntStateOf(0) }
    val lead = page.hero.getOrNull(turn % page.hero.size.coerceAtLeast(1))
    val shown = (if (atTop) lead else on ?: lead) ?: page.shelves.first().cards.first()
    val start = remember { FocusRequester() }
    LaunchedEffect(turn, atTop) {
        if (atTop && page.hero.size > 1) {
            delay(TURN)
            turn = (turn + 1) % page.hero.size
        }
    }
    val still = look.still
    val top by animateDpAsState(if (atTop) 316.dp else 158.dp, tween(if (still) 0 else 250), label = "top")
    Box(Modifier.fillMaxSize()) {
        Crossfade(
            shown.backdrop ?: shown.landscape,
            Modifier.align(Alignment.TopEnd).width(720.dp).height(if (atTop) 370.dp else 290.dp).runsOut(),
            animationSpec = tween(if (still) 0 else 400),
            label = "picture",
        ) { Picture(it, Modifier.fillMaxSize()) }
        Column(Modifier.fillMaxSize()) {
            Column(
                Modifier.height(top).padding(start = Side, top = 27.dp).widthIn(max = 460.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp, if (atTop) Alignment.Bottom else Alignment.Top),
            ) {
                if (atTop) {
                    HeroTitle(shown)
                } else {
                    Text(shown.title, style = Type.xxl, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                val facts = (shown.facts + listOfNotNull(shown.left)).ifEmpty { listOf(shown.line) }.filter { it.isNotEmpty() }
                if (facts.isNotEmpty()) {
                    Text(facts.joinToString(" \u00b7 "), color = look.inkMuted, style = Type.sm, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                shown.overview?.let { Text(it, style = Type.sm, maxLines = if (atTop) 3 else 2, overflow = TextOverflow.Ellipsis) }
                if (atTop) {
                    Row(Modifier.padding(top = 8.dp, bottom = 8.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                        PlayButton(
                            shown,
                            { if (shown.playable) play(shown) else navigator.open(shown) },
                            Modifier.widthIn(min = 150.dp, max = 240.dp).focusRequester(start),
                        )
                        Button(stringResource(R.string.home_details), { navigator.open(shown) }, kind = Kind.Quiet)
                    }
                    // Coming back up, the remote goes to Play.
                    LaunchedEffect(Unit) { if (on != null) runCatching { start.requestFocus() } }
                }
            }
            LazyColumn(
                Modifier.fillMaxWidth().weight(1f).onPreviewKeyEvent { event ->
                    val up = event.key == Key.DirectionUp && event.type == KeyEventType.KeyDown
                    if (up && !atTop && row == 0 && page.hero.isNotEmpty()) {
                        atTop = true
                        true
                    } else {
                        false
                    }
                },
                contentPadding = PaddingValues(top = 8.dp, bottom = pageEnd()),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                itemsIndexed(page.shelves, key = { _, shelf -> shelf.title }) { index, shelf ->
                    CardShelf(
                        shelf.title,
                        shelf.cards,
                        onOpen = if (shelf.landscape) play else navigator::open,
                        landscape = shelf.landscape,
                        onMenu = onMenu,
                        onFocus = {
                            on = it
                            row = index
                            atTop = false
                        },
                    )
                }
            }
        }
    }
}
