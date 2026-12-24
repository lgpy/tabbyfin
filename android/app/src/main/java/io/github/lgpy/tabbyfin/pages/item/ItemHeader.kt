package io.github.lgpy.tabbyfin.pages.item

import io.github.lgpy.tabbyfin.ui.tv
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.CutText
import io.github.lgpy.tabbyfin.Route
import io.github.lgpy.tabbyfin.LocalNavigator
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.bridge.CardKind
import io.github.lgpy.tabbyfin.bridge.ItemPage as ItemPageData
import io.github.lgpy.tabbyfin.bridge.Note
import io.github.lgpy.tabbyfin.bridge.Source
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.HeroFrame
import io.github.lgpy.tabbyfin.ui.HeroTitle
import io.github.lgpy.tabbyfin.ui.heroAction
import io.github.lgpy.tabbyfin.ui.wide
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Picture
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Tag
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import java.util.Locale
import java.time.Instant
import java.time.ZoneId

/** Whether the More sheet would have anything in it. */
internal val ItemPageData.hasMore: Boolean
    get() = with(actions) {
        fromStart || shuffle || trailer || togglePlayed || toggleFavorite || addToPlaylist || editPlaylist ||
            deletePlaylist || download || searchSubtitles || syncSubtitles || mediaInfo || versions
    }

/** The page's top: the picture band, the item's logo or name, its meta line and one action. */
@Composable
fun ItemHero(page: ItemPageData, source: Source?, isShow: Boolean, onPrimary: () -> Unit, onMore: () -> Unit) {
    val look = look
    val card = page.card
    val shown = if (card.kind == CardKind.SEASON) page.series ?: card else card
    val targetCard = if (isShow) page.upNext ?: card else card
    val navigator = LocalNavigator.current
    HeroFrame({ Picture(page.heroPicture, it, page.heroBlurHash) }) {
        if (card.kind == CardKind.EPISODE) {
            val seriesId = card.seriesId
            Row(
                Modifier
                    .focusRing(Shapes.card)
                    .clip(Shapes.card)
                    .then(
                        if (seriesId != null) {
                            Modifier.clickable(role = Role.Button) { navigator.open(Route.Item(seriesId)) }
                        } else {
                            Modifier
                        },
                    ),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    card.title,
                    Modifier.weight(1f, fill = false),
                    style = Type.xl,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (seriesId != null) Icon(Icons.ChevronRight, null, Modifier.size(24.dp))
            }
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
        if (!wide && !tv) return@HeroFrame PhoneActions(page, source, null, onPrimary, onMore)
        val note = noteText(source?.note ?: page.note)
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
                    heroAction(),
                    icon = Icons.PlayArrow,
                    note = note.takeIf { it.isNotEmpty() },
                    progress = targetCard.progress,
                )
            } else if (page.hasMore && !wide) {
                Spacer(Modifier.weight(1f))
            }
            if (page.hasMore) {
                RoundButton(Icons.MoreHoriz, stringResource(R.string.item_more), onMore, size = 44.dp, iconSize = 22.dp)
            }
        }
    }
}

/** The meta line: year, runtime, rating, the star and score, then the item's tail. */
@Composable
internal fun MetaLine(page: ItemPageData, source: Source?) {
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
    val tagline = page.tagline?.takeIf { it.isNotEmpty() }
    Column(
        Modifier.fillMaxWidth().padding(horizontal = Side),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        if (tagline != null) {
            Text(tagline, color = look.inkMuted, style = Type.base, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        val overview = card.overview?.takeIf { it.isNotEmpty() }
        if (overview != null) CutText(overview, rows, open, onToggle)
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

/** What the main button says at its right: what's left, when it will be over, or both. */
@Composable
internal fun noteText(note: Note): String {
    val ends = note.endsAtMs?.let { stringResource(R.string.item_ends_note, clock(it.toLong())) }
    return listOfNotNull(note.left, ends).joinToString(" · ")
}

/** A moment on the reader's own clock, `23:41`. */
private fun clock(ms: Long): String {
    val time = Instant.ofEpochMilli(ms).atZone(ZoneId.systemDefault()).toLocalTime()
    return String.format(Locale.ROOT, "%02d:%02d", time.hour, time.minute)
}
