package io.github.lgpy.tabbyfin.pages.item

import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.border
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.PageMore
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.Episode
import io.github.lgpy.tabbyfin.bridge.ItemPage as ItemPageData
import io.github.lgpy.tabbyfin.bridge.Source
import io.github.lgpy.tabbyfin.pages.CastButton
import io.github.lgpy.tabbyfin.pages.SyncPlayButton
import io.github.lgpy.tabbyfin.topRoom
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.HeroFrame
import io.github.lgpy.tabbyfin.ui.HeroTitle
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Picture
import io.github.lgpy.tabbyfin.ui.ProgressLine
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.fadesOut
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.ui.wide

/** The most episodes a season draws a tick each for: past it, they're one bar. */
private const val TICKS = 26

/** Play, and beside it how to watch: with others, or on a TV. More is in the page's corner. */
@Composable
fun PhoneActions(page: ItemPageData, source: Source?, label: String?, onPrimary: () -> Unit, onMore: () -> Unit) {
    val target = page.upNext ?: page.card
    PageMore(onMore.takeIf { page.hasMore })
    val primary = page.primary ?: return
    val note = noteText(source?.note ?: page.note)
    Row(
        Modifier.fillMaxWidth().padding(top = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Button(
            label ?: primary.label,
            onPrimary,
            Modifier.weight(1f).heightIn(min = 52.dp),
            icon = Icons.PlayArrow,
            note = note.takeIf { it.isNotEmpty() },
            progress = target.progress,
        )
        SyncPlayButton(size = 52.dp, shape = Shapes.control)
        CastButton(size = 52.dp, shape = Shapes.control)
    }
}

/** A show's top is its next episode: that one's still, its name and what happens in it. */
@Composable
fun ShowHero(page: ItemPageData, next: Card, started: Boolean, source: Source?, onPrimary: () -> Unit, onMore: () -> Unit) {
    val look = look
    val still = (next.landscape ?: page.heroPicture)?.wide(1280)
    // "S1:E2 · Name"
    val number = next.line.substringBefore(" \u00b7 ")
    val name = next.line.substringAfter(" \u00b7 ", "")
    HeroFrame({ Picture(still, it) }, height = 340.dp) {
        HeroTitle(page.series ?: page.card)
        Column {
            Text(
                stringResource(R.string.item_up_next, number),
                color = look.brand,
                style = Type.sm,
                fontWeight = FontWeight.SemiBold,
            )
            if (name.isNotEmpty()) {
                Text(
                    name,
                    Modifier.padding(top = 2.dp),
                    style = Type.xxl,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        PhoneActions(page, source, playWords(next), onPrimary, onMore)
        // Before the first episode the page says what the show is instead.
        if (started) {
            next.overview?.takeIf { it.isNotEmpty() }?.let {
                Text(it, style = Type.base, maxLines = 3, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/** A film's top: its poster, over itself out of focus. */
@Composable
fun FilmHero(page: ItemPageData, source: Source?, onPrimary: () -> Unit, onMore: () -> Unit) {
    val look = look
    val card = page.card
    val shape = RoundedCornerShape(14.dp)
    val top = topRoom()
    Box(Modifier.fillMaxWidth()) {
        Box(Modifier.fillMaxWidth().height(top + 310.dp).fadesOut(200.dp)) {
            Picture(card.poster ?: card.backdrop, Modifier.fillMaxSize().blur(28.dp), card.blurHash)
            // The clock reads over it, and the poster stands out from it.
            Box(Modifier.fillMaxSize().background(look.backdropTop.copy(alpha = 0.25f)))
            Box(
                Modifier.fillMaxWidth().height(110.dp)
                    .background(Brush.verticalGradient(listOf(look.backdropTop.copy(alpha = 0.7f), Color.Transparent))),
            )
        }
        Column(
            Modifier.fillMaxWidth().padding(top = top).padding(horizontal = Side),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Picture(
                card.poster?.wide(800),
                Modifier.size(196.dp, 294.dp).shadow(20.dp, shape).clip(shape),
                card.blurHash,
            )
            Text(
                card.title,
                Modifier.padding(top = 18.dp, bottom = 4.dp).semantics { heading() },
                style = Type.title.copy(fontSize = Type.xxl.fontSize * 1.15f, lineHeight = Type.xxl.lineHeight * 1.15f),
                textAlign = TextAlign.Center,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
            MetaLine(page, source)
            Spacer(Modifier.height(12.dp))
            PhoneActions(page, source, playWords(card), onPrimary, onMore)
        }
    }
}

@Composable
private fun playWords(card: Card) = stringResource(if (card.resumeMs != null) R.string.item_resume else R.string.item_play)

/** A season as a strip: a tick an episode, filled once watched, and ringed for the next. */
@Composable
fun SeasonStrip(season: Card, episodes: List<Episode>?, nextId: String?, open: Boolean, onOpen: () -> Unit) {
    val look = look
    val total = episodes?.size ?: season.episodes?.toInt() ?: 0
    val seen = episodes?.count { it.card.watched } ?: (total - season.unwatched.toInt()).coerceAtLeast(0)
    val count = if (total > 0) stringResource(R.string.item_season_seen, seen, total) else ""
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = Side - 8.dp)
            .focusRing(Shapes.card)
            .clip(Shapes.card)
            .then(if (open) Modifier.background(look.surface) else Modifier)
            .combinedClickable(role = Role.Button, onClick = onOpen)
            .semantics {
                contentDescription = season.title + ", " + count
                selected = open
            }
            .heightIn(min = 44.dp)
            .padding(horizontal = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            season.title,
            Modifier.widthIn(min = 68.dp, max = 120.dp),
            style = Type.sm,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(if (total > 14) 2.dp else 4.dp)) {
            if (total in 1..TICKS) {
                repeat(total) { index ->
                    val card = episodes?.get(index)?.card
                    val watched = card?.watched ?: (index < seen)
                    val next = card != null && card.id == nextId
                    Box(
                        Modifier
                            .weight(1f)
                            .height(8.dp)
                            .clip(CircleShape)
                            .background(if (watched) look.brand else look.track)
                            .then(if (next) Modifier.border(2.dp, look.brand, CircleShape) else Modifier),
                    )
                }
            } else {
                Box(Modifier.weight(1f).height(8.dp).clip(CircleShape).background(look.track)) {
                    val part = if (total > 0) seen / total.toFloat() else if (season.watched) 1f else 0f
                    Box(Modifier.fillMaxWidth(part).height(8.dp).clip(CircleShape).background(look.brand))
                }
            }
        }
        if (count.isNotEmpty()) Text(count, color = look.inkMuted, style = Type.xs)
    }
}

/** An episode in a phone's list: its still, its name and how long it is. */
@Composable
fun EpisodeRow(episode: Episode, next: Boolean, onOpen: () -> Unit, onMenu: () -> Unit) {
    val look = look
    val card = episode.card
    Row(
        Modifier
            .fillMaxWidth()
            .focusRing(Shapes.card)
            .combinedClickable(role = Role.Button, onLongClick = onMenu, onClick = onOpen)
            .padding(horizontal = Side, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier.size(128.dp, 72.dp).clip(Shapes.card)
                .then(if (next) Modifier.border(2.dp, look.brand, Shapes.card) else Modifier),
        ) {
            Picture(card.landscape ?: card.backdrop ?: card.poster, Modifier.fillMaxSize(), card.blurHash)
            if (card.watched) Box(Modifier.fillMaxSize().background(look.backdropTop.copy(alpha = 0.45f)))
            if (next) Box(Modifier.fillMaxSize().border(2.dp, look.brand, Shapes.card))
            card.progress?.let { ProgressLine(it, Modifier.align(Alignment.BottomCenter).padding(8.dp)) }
        }
        Column(Modifier.weight(1f)) {
            Text(episode.title, style = Type.base, maxLines = 2, overflow = TextOverflow.Ellipsis)
            episode.length?.let { Text(it, Modifier.padding(top = 2.dp), color = look.inkMuted, style = Type.sm) }
        }
        if (card.watched) {
            Icon(Icons.Check, stringResource(R.string.item_watched), Modifier.size(22.dp), tint = look.brand)
        }
    }
}

/** A line that opens the rest of a list, or closes it again. */
@Composable
fun MoreLine(words: String, onClick: () -> Unit) {
    Row(
        Modifier
            .padding(horizontal = Side - 12.dp)
            .focusRing(Shapes.card)
            .clip(Shapes.card)
            .combinedClickable(role = Role.Button, onClick = onClick)
            .heightIn(min = 48.dp)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) { Text(words, color = look.brand, style = Type.sm, fontWeight = FontWeight.SemiBold) }
}

/** The part of a season the page shows by itself: what comes after the next episode, else its end. */
internal fun ahead(episodes: List<Episode>, nextId: String?): List<Episode> {
    if (episodes.size <= AHEAD) return episodes
    val at = episodes.indexOfFirst { it.card.id == nextId }
    if (at < 0) return episodes.take(AHEAD)
    return episodes.drop(at + 1).take(AHEAD).ifEmpty { episodes.takeLast(AHEAD) }
}

private const val AHEAD = 4
