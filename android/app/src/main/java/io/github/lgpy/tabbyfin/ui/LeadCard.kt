package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.Icon
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.CardKind
import io.github.lgpy.tabbyfin.pages.settings.rememberDeviceSettings
import java.time.Instant
import java.time.ZoneId
import java.util.Locale
import kotlinx.coroutines.delay

private val Corner = RoundedCornerShape(28.dp)

/** How wide the pictures that fill the page are asked for, in pixels. */
private const val PAGE_PX = 1280

/** How tall the lead is: as in the mockup, and never most of a small phone. */
private val leadHeight: Dp
    @Composable get() = (LocalConfiguration.current.screenHeightDp * 0.56f).dp.coerceIn(320.dp, 500.dp)

/** The time now, in milliseconds, kept up while it's shown. */
@Composable
fun now(): Long {
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) {
        while (true) {
            delay(20_000)
            now = System.currentTimeMillis()
        }
    }
    return now
}

/** A moment on the reader's own clock, `23:41`. */
fun clock(ms: Long): String {
    val time = Instant.ofEpochMilli(ms).atZone(ZoneId.systemDefault()).toLocalTime()
    return String.format(Locale.ROOT, "%02d:%02d", time.hour, time.minute)
}

/** What's left of an item and when it will be over, played now. */
@Composable
fun endsNote(card: Card): String? {
    val length = card.runtimeMs?.toLong() ?: return card.left
    val ends = stringResource(R.string.item_ends_note, clock(now() + length - (card.resumeMs?.toLong() ?: 0)))
    return listOfNotNull(card.left, ends).joinToString(" \u00b7 ")
}

/** What Home opens on: the thing to carry on with, and beside it the next ones. */
@Composable
fun Lead(
    cards: List<Card>,
    line: (Card) -> String,
    onPlay: (Card) -> Unit,
    onOpen: (Card) -> Unit,
    onMenu: (Card) -> Unit,
    /** How far it keeps from its sides, on a page that doesn't already. */
    side: Dp = Side,
) {
    val once = remember(cards) { cards.distinctBy { it.id } }
    val pager = rememberPagerState { once.size }
    HorizontalPager(
        pager,
        Modifier.fillMaxWidth(),
        // The next one shows at the side.
        contentPadding = PaddingValues(start = side, end = side + if (once.size > 1) 20.dp else 0.dp),
        pageSpacing = 10.dp,
        key = { once[it].id },
    ) { page ->
        val card = once[page]
        LeadCard(card, line(card), { onPlay(card) }, { onOpen(card) }, { onMenu(card) })
    }
}

/** An item as tall as most of the page: its picture, its name and Play over its end. */
@Composable
private fun LeadCard(card: Card, line: String, onPlay: () -> Unit, onOpen: () -> Unit, onMenu: () -> Unit) {
    val hidden = card.spoiler && rememberDeviceSettings().hideSpoilers
    // A film's poster fills the card. A still is wide: it takes the top, and runs out under the words.
    val still = card.kind == CardKind.EPISODE || card.poster == null
    val picture = if (still) (if (hidden) card.backdrop else card.landscape ?: card.backdrop) else card.poster
    Box(
        Modifier
            .fillMaxWidth()
            .height(leadHeight)
            .focusRing(Corner)
            .clip(Corner)
            .background(Look.Dark.backdropTop)
            .combinedClickable(role = Role.Button, onLongClick = onMenu, onClick = onOpen),
    ) {
        Picture(
            picture?.wide(PAGE_PX),
            Modifier.fillMaxWidth().fillMaxHeight(if (still) 0.74f else 1f),
            card.blurHash.takeUnless { still },
        )
        val ground = Look.Dark.backdropTop
        Box(
            Modifier.fillMaxSize().background(
                Brush.verticalGradient(
                    0.34f to Color.Transparent,
                    0.73f to ground.copy(alpha = if (still) 1f else 0.82f),
                    1f to ground.copy(alpha = if (still) 1f else 0.95f),
                ),
            ),
        )
        Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth().padding(20.dp)) {
            Text(
                card.title,
                Modifier.semantics { heading() },
                color = Color.White,
                style = Type.xxl,
                fontWeight = FontWeight.SemiBold,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            if (line.isNotEmpty()) {
                Text(
                    line,
                    Modifier.padding(top = 4.dp),
                    color = Look.Dark.ink.copy(alpha = 0.85f),
                    style = Type.sm,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            card.progress?.let { ProgressLine(it, Modifier.padding(top = 14.dp)) }
            Wear(Look.Dark.copy(still = look.still)) {
                Button(
                    stringResource(if (card.resumeMs != null) R.string.item_resume else R.string.item_play),
                    if (card.playable) onPlay else onOpen,
                    Modifier.fillMaxWidth().padding(top = 14.dp),
                    icon = Icons.PlayArrow,
                    note = if (card.playable) endsNote(card) else null,
                )
            }
        }
    }
}

/** A row of its own that leads somewhere, with the mascot at its start. */
@Composable
fun LeadRow(title: String, words: String, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val look = look
    Row(
        modifier
            .fillMaxWidth()
            .padding(horizontal = Side)
            .focusRing(Shapes.panel)
            .clip(Shapes.panel)
            .background(look.surface)
            .border(1.dp, look.surfaceBorder, Shapes.panel)
            .combinedClickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 11.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Mascot(Face.Cute, size = 42.dp)
        Column(Modifier.weight(1f)) {
            Text(title, style = Type.base, fontWeight = FontWeight.SemiBold)
            Text(words, color = look.inkMuted, style = Type.sm)
        }
        Icon(Icons.ChevronRight, null, tint = look.brand)
    }
}
