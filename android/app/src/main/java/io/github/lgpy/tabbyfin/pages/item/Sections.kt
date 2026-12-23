package io.github.lgpy.tabbyfin.pages.item

import androidx.compose.runtime.remember
import io.github.lgpy.tabbyfin.ui.inOneParagraph
import io.github.lgpy.tabbyfin.ui.WatchedMark
import io.github.lgpy.tabbyfin.ui.tv
import io.github.lgpy.tabbyfin.remembersFocus
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Route
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.Chapter
import io.github.lgpy.tabbyfin.bridge.Episode
import io.github.lgpy.tabbyfin.bridge.Person
import io.github.lgpy.tabbyfin.bridge.PlaylistEntry
import io.github.lgpy.tabbyfin.ui.Avatar
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Heading
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.Picture
import io.github.lgpy.tabbyfin.ui.ProgressLine
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Spinner
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look

/** A show's seasons as posters 64 × 96: the open one ringed brand, the others veiled. */
@Composable
fun SeasonsShelf(seasons: List<Card>, openId: String, onOpen: (String) -> Unit) {
    val look = look
    LazyRow(
        contentPadding = PaddingValues(horizontal = Side, vertical = if (tv) 12.dp else 0.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        items(seasons, key = { it.id }) { season ->
            val open = season.id == openId
            Column(
                Modifier
                    .width(64.dp)
                    .focusRing(Shapes.card)
                    .clickable(role = Role.Button) { onOpen(season.id) }
                    .semantics {
                        contentDescription = season.title
                        selected = open
                    },
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Box(Modifier.width(64.dp).height(96.dp).clip(Shapes.card)) {
                    Picture(season.poster, Modifier.fillMaxSize(), season.blurHash)
                    if (!open) {
                        Box(Modifier.fillMaxSize().background(look.backdropTop.copy(alpha = 0.35f)))
                    }
                    if (open) {
                        Box(Modifier.fillMaxSize().border(2.5.dp, look.brand, Shapes.card))
                    }
                }
                Text(
                    season.title,
                    Modifier.fillMaxWidth().padding(top = 6.dp),
                    color = if (open) look.brand else look.inkMuted,
                    style = Type.xs,
                    textAlign = TextAlign.Center,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/** The open season's name and its facts, or its wait or failure. */
@Composable
fun SeasonFacts(name: String, facts: String?, loading: Boolean, problem: String?, onRetry: () -> Unit) {
    val look = look
    Column(
        Modifier.fillMaxWidth().padding(horizontal = Side),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        if (name.isNotEmpty()) {
            Text(name, Modifier.semantics { heading() }, color = look.ink, style = Type.xl)
        }
        when {
            loading -> Spinner()
            problem != null -> Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(problem, color = look.inkMuted, style = Type.sm, modifier = Modifier.weight(1f))
                Button(stringResource(R.string.widget_retry), onRetry, kind = Kind.Quiet)
            }
            facts != null -> Text(facts, color = look.inkMuted, style = Type.sm)
        }
    }
}

/** The open season's episodes as one sideways shelf, started on the next one, or on the one whose
 * page this is ([hereId]). */
@Composable
fun EpisodeShelf(
    seasonKey: String,
    episodes: List<Episode>,
    nextId: String?,
    onOpen: (String) -> Unit,
    onMenu: (Card) -> Unit,
    onPlay: (Episode) -> Unit,
    hereId: String? = null,
) {
    val look = look
    if (episodes.isEmpty()) {
        Text(
            stringResource(R.string.item_no_episodes),
            Modifier.padding(horizontal = Side, vertical = 12.dp),
            color = look.inkMuted,
            style = Type.sm,
        )
        return
    }
    key(seasonKey, episodes.size) {
        val initial = episodes.indexOfFirst { it.card.id == (hereId ?: nextId) }.coerceAtLeast(0)
        val state = rememberLazyListState(initialFirstVisibleItemIndex = initial)
        LazyRow(
            state = state,
            contentPadding = PaddingValues(horizontal = Side, vertical = if (tv) 12.dp else 0.dp),
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            items(episodes, key = { it.card.id }) { episode ->
                EpisodeItem(episode, episode.card.id == nextId, episode.card.id == hereId, onOpen, onMenu, onPlay)
            }
        }
    }
}

@Composable
private fun EpisodeItem(
    episode: Episode,
    next: Boolean,
    here: Boolean,
    onOpen: (String) -> Unit,
    onMenu: (Card) -> Unit,
    onPlay: (Episode) -> Unit,
) {
    val look = look
    val card = episode.card
    val title = episode.title
    Column(Modifier.width(280.dp)) {
        Box(
            Modifier
                .width(280.dp)
                .height(157.5.dp)
                .remembersFocus(card.id)
                .focusRing(Shapes.card)
                .clip(Shapes.card)
                .combinedClickable(role = Role.Button, onLongClick = { onMenu(card) }) { onOpen(card.id) }
                .semantics { contentDescription = title },
        ) {
            Picture(card.landscape ?: card.backdrop ?: card.poster, Modifier.fillMaxSize(), card.blurHash)
            if (card.watched) WatchedMark(Modifier.align(Alignment.TopEnd).padding(8.dp))
            card.progress?.let { ProgressLine(it, Modifier.align(Alignment.BottomCenter).padding(10.dp)) }
            if (here && !tv) Box(Modifier.fillMaxSize().border(2.dp, look.brand, Shapes.card))
            // A television plays the next one from the page's main button.
            if (next && !tv) {
                Box(Modifier.fillMaxSize().border(2.dp, look.brand, Shapes.card))
                val playLabel = stringResource(R.string.item_play_episode, title)
                Box(
                    Modifier
                        .align(Alignment.Center)
                        .size(48.dp)
                        .focusRing(CircleShape)
                        .clip(CircleShape)
                        .background(look.brand)
                        .clickable(role = Role.Button) { onPlay(episode) }
                        .semantics { contentDescription = playLabel },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.PlayArrow, null, Modifier.size(28.dp), tint = look.brandForeground)
                }
            }
        }
        Row(Modifier.fillMaxWidth().padding(top = 10.dp)) {
            Text(title, Modifier.weight(1f), color = look.ink, style = Type.base, maxLines = 1, overflow = TextOverflow.Ellipsis)
            episode.length?.let {
                Text(it, Modifier.padding(start = 8.dp), color = look.inkMuted, style = Type.xs)
            }
        }
        card.overview?.takeIf { it.isNotEmpty() }?.let {
            Text(
                remember(it) { it.inOneParagraph() },
                Modifier.padding(top = 2.dp),
                color = look.inkMuted,
                style = Type.sm,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** A film's or an episode's chapters: their picture, name and start; choosing one plays from it. */
@Composable
fun ChaptersShelf(chapters: List<Chapter>, onPlay: (ULong) -> Unit) {
    val look = look
    Column {
        Heading(stringResource(R.string.item_chapters))
        LazyRow(
            contentPadding = PaddingValues(horizontal = Side, vertical = if (tv) 12.dp else 0.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            itemsIndexed(chapters, key = { index, _ -> "chapter-$index" }) { _, chapter ->
                Column(
                        Modifier
                            .width(220.dp)
                            .focusRing(Shapes.card)
                            .clickable(role = Role.Button) { onPlay(chapter.startMs) }
                            .semantics { contentDescription = "${chapter.name}, ${chapter.startText}" },
                    ) {
                        if (chapter.picture != null) {
                            Picture(chapter.picture, Modifier.width(220.dp).height(124.dp).clip(Shapes.card))
                        } else {
                            Box(
                                Modifier.width(220.dp).height(124.dp).clip(Shapes.card).background(look.inset),
                                contentAlignment = Alignment.Center,
                            ) {
                                Icon(Icons.Movie, null, Modifier.size(32.dp), tint = look.inkMuted)
                            }
                        }
                        Text(
                            chapter.name,
                            Modifier.padding(top = 6.dp),
                            color = look.ink,
                            style = Type.sm,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(chapter.startText, color = look.inkMuted, style = Type.xs)
                }
            }
        }
    }
}

/** Cast and crew: round faces over their name and part, opening their person page. */
@Composable
fun CastShelf(cast: List<Person>) {
    val look = look
    val navigator = LocalNavigator.current
    Column {
        Heading(stringResource(R.string.item_cast_and_crew))
        LazyRow(
            contentPadding = PaddingValues(horizontal = Side, vertical = if (tv) 12.dp else 6.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            items(cast, key = { it.id }) { person ->
                val label = listOfNotNull(person.name, person.role).joinToString(" · ")
                Column(
                    Modifier
                        .width(84.dp)
                        .clickable(role = Role.Button) { navigator.open(Route.Person(person.id)) }
                        .semantics { contentDescription = label },
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    if (person.picture != null) {
                        Picture(
                            person.picture,
                            Modifier.size(64.dp).clip(CircleShape),
                            scale = ContentScale.Crop,
                        )
                    } else {
                        Avatar(person.name, size = 64.dp)
                    }
                    Text(
                        person.name,
                        Modifier.fillMaxWidth().padding(top = 6.dp),
                        color = look.ink,
                        style = Type.sm,
                        textAlign = TextAlign.Center,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    person.role?.takeIf { it.isNotEmpty() }?.let {
                        Text(
                            it,
                            Modifier.fillMaxWidth(),
                            color = look.inkMuted,
                            style = Type.xs,
                            textAlign = TextAlign.Center,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
    }
}

/** One entry of a playlist: its place, poster, name and line, its Watched toggle and handles. */
@Composable
fun PlaylistRow(
    entry: PlaylistEntry,
    index: Int,
    onOpen: () -> Unit,
    onMenu: () -> Unit,
    onWatched: () -> Unit,
    onUp: (() -> Unit)?,
    onDown: (() -> Unit)?,
    onRemove: (() -> Unit)?,
) {
    val look = look
    val card = entry.card
    val watchedLabel = stringResource(if (card.watched) R.string.item_watched else R.string.item_mark_watched)
    Column(Modifier.fillMaxWidth().padding(horizontal = Side)) {
        Column(
            Modifier
                .fillMaxWidth()
                .focusRing(Shapes.card)
                .clip(Shapes.card)
                .background(look.inset)
                .combinedClickable(role = Role.Button, onLongClick = onMenu, onClick = onOpen),
        ) {
            Row(
                Modifier.fillMaxWidth().padding(start = 10.dp, end = 6.dp, top = 10.dp, bottom = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text("${index + 1}", Modifier.widthIn(min = 22.dp), color = look.inkMuted, style = Type.xs)
                Box(Modifier.width(40.dp).height(56.dp).clip(Shapes.card)) {
                    Picture(card.poster, Modifier.fillMaxSize(), card.blurHash)
                }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(entry.heading, color = look.ink, style = Type.base, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    if (entry.detail.isNotEmpty()) {
                        Text(entry.detail, color = look.inkMuted, style = Type.xs, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
                RoundButton(
                    if (card.watched) Icons.CheckCircle else Icons.CheckCircleOutline,
                    watchedLabel,
                    onWatched,
                    size = 36.dp,
                    iconSize = 20.dp,
                    frosted = false,
                    on = card.watched,
                )
            }
            if (onUp != null || onDown != null || onRemove != null) {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 2.dp),
                    horizontalArrangement = Arrangement.End,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (onUp != null) {
                        RoundButton(Icons.ArrowUpward, stringResource(R.string.widget_move_up), onUp, size = 32.dp, iconSize = 18.dp, frosted = false)
                    }
                    if (onDown != null) {
                        RoundButton(Icons.ArrowDownward, stringResource(R.string.widget_move_down), onDown, size = 32.dp, iconSize = 18.dp, frosted = false)
                    }
                    if (onRemove != null) {
                        RoundButton(Icons.Delete, stringResource(R.string.widget_remove_from_playlist), onRemove, size = 32.dp, iconSize = 18.dp, frosted = false)
                    }
                }
            }
        }
    }
}