package io.github.lgpy.tabbyfin.pages.item

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.CardKind
import io.github.lgpy.tabbyfin.bridge.ItemPage as ItemPageData
import io.github.lgpy.tabbyfin.bridge.Note
import io.github.lgpy.tabbyfin.bridge.Source
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Heading
import io.github.lgpy.tabbyfin.ui.HeroTitle
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Picture
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Tag
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import java.time.Instant
import java.time.ZoneId
import java.util.Locale

private val BAND = 300.dp
private const val WORDS_OVERLAP = 70
private val WASH = 110.dp
private val FADE = 140.dp

/** The page's top: the picture band, the item's logo or name, its meta line and one action. */
@Composable
fun ItemHero(page: ItemPageData, source: Source?, isShow: Boolean, onPrimary: () -> Unit, onMore: () -> Unit) {
    val look = look
    val card = page.card
    val shown = if (card.kind == CardKind.SEASON) page.series ?: card else card
    val targetCard = if (isShow) page.upNext ?: card else card
    val note = noteText(source?.note ?: page.note)
    val actions = page.actions
    val hasMore = actions.fromStart || actions.shuffle || actions.trailer || actions.togglePlayed ||
        actions.toggleFavorite || actions.addToPlaylist || actions.editPlaylist || actions.deletePlaylist ||
        actions.download || actions.searchSubtitles || actions.syncSubtitles || actions.mediaInfo || actions.versions
    Box(Modifier.fillMaxWidth()) {
        Box(Modifier.fillMaxWidth().height(BAND)) {
            Picture(page.heroPicture, Modifier.fillMaxSize(), page.heroBlurHash)
            Box(
                Modifier.fillMaxWidth().height(WASH)
                    .background(Brush.verticalGradient(listOf(look.backdropTop.copy(alpha = 0.7f), Color.Transparent))),
            )
            Box(
                Modifier.fillMaxWidth().height(FADE).align(Alignment.BottomCenter)
                    .background(Brush.verticalGradient(listOf(look.backdropTop.copy(alpha = 0f), look.backdropTop))),
            )
        }
        Column(
            Modifier.fillMaxWidth().padding(top = (BAND - WORDS_OVERLAP.dp)).padding(horizontal = Side),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (card.kind == CardKind.EPISODE) {
                Text(
                    page.nameText,
                    Modifier.semantics { heading() },
                    style = Type.title,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            } else {
                HeroTitle(shown)
            }
            MetaLine(page, source)
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val primary = page.primary
                if (primary != null) {
                    Button(
                        primary.label,
                        onPrimary,
                        Modifier.weight(1f),
                        icon = Icons.PlayArrow,
                        note = note.takeIf { it.isNotEmpty() },
                        progress = targetCard.progress,
                    )
                } else if (hasMore) {
                    Spacer(Modifier.weight(1f))
                }
                if (hasMore) {
                    RoundButton(Icons.MoreHoriz, stringResource(R.string.item_more), onMore, size = 44.dp, iconSize = 22.dp)
                }
            }
        }
    }
}

/** The meta line: year, runtime, rating, the star and score, then the item's tail. */
@Composable
private fun MetaLine(page: ItemPageData, source: Source?) {
    val look = look
    val parts = source?.metaParts ?: page.metaParts
    val score = page.score
    val tail = page.tail
    if (parts.isEmpty() && score == null && tail.isEmpty()) return
    val text: AnnotatedString = buildAnnotatedString {
        var written = false
        if (parts.isNotEmpty()) {
            append(parts.joinToString(" · "))
            written = true
        }
        if (score != null) {
            if (written) append(" · ")
            withStyle(SpanStyle(color = look.warning)) { append("★") }
            append(" ")
            append(String.format(Locale.getDefault(), "%.1f", score))
            written = true
        }
        if (tail.isNotEmpty()) {
            if (written) append(" · ")
            append(tail)
        }
    }
    Text(
        text,
        Modifier.semantics { contentDescription = text.text },
        color = look.inkMuted,
        style = Type.sm,
    )
}

/** The tagline and synopsis, cut to a few lines until More opens the rest. */
@Composable
fun Summary(page: ItemPageData, isShow: Boolean, open: Boolean, onToggle: () -> Unit) {
    val look = look
    val card = page.card
    val rows = if (isShow) 3 else 4
    var overflowed by remember(card.id) { mutableStateOf(false) }
    val tagline = page.tagline?.takeIf { it.isNotEmpty() }
    Column(
        Modifier.fillMaxWidth().padding(horizontal = Side),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        if (tagline != null) {
            Text(tagline, color = look.inkMuted, style = Type.base, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        val overview = card.overview?.takeIf { it.isNotEmpty() }
        if (overview != null) {
            Text(
                overview,
                color = look.ink,
                style = Type.base,
                maxLines = if (open) Int.MAX_VALUE else rows,
                overflow = TextOverflow.Ellipsis,
                onTextLayout = { if (!open) overflowed = it.hasVisualOverflow },
            )
            if (open || overflowed) {
                val words = stringResource(if (open) R.string.item_less else R.string.item_more)
                val name = stringResource(if (open) R.string.item_show_less else R.string.item_show_more)
                Box(
                    Modifier
                        .heightIn(min = 48.dp)
                        .clickable(role = Role.Button, onClick = onToggle)
                        .semantics { contentDescription = name },
                    contentAlignment = Alignment.CenterStart,
                ) {
                    Text(words, color = look.brand, style = Type.sm, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}

/** The item's genres, studios and tags as quiet pills under its synopsis. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ItemTags(page: ItemPageData) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = Side),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (page.genres.isNotEmpty()) TagGroup(R.string.library_values_genres, page.genres)
        if (page.studios.isNotEmpty()) TagGroup(R.string.item_studios, page.studios)
        if (page.tags.isNotEmpty()) TagGroup(R.string.library_values_tags, page.tags)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun TagGroup(name: Int, values: List<String>) {
    val look = look
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(stringResource(name), color = look.inkMuted, style = Type.xs, fontWeight = FontWeight.SemiBold)
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            for (value in values) Tag(value)
        }
    }
}

/** Formats when the item will be over in the reader's own clock, `23:41`. */
private fun clock(atMs: ULong): String {
    val time = Instant.ofEpochMilli(atMs.toLong()).atZone(ZoneId.systemDefault()).toLocalTime()
    return String.format(Locale.ROOT, "%02d:%02d", time.hour, time.minute)
}

/** What the main button says at its right: what's left, when it will be over, or both. */
@Composable
private fun noteText(note: Note): String {
    val ends = note.endsAtMs?.let { stringResource(R.string.item_ends_note, clock(it)) }
    return listOfNotNull(note.left, ends).joinToString(" · ")
}