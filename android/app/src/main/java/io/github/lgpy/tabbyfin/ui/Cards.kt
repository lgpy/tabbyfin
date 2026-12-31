package io.github.lgpy.tabbyfin.ui

import io.github.lgpy.tabbyfin.remembersFocus
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.painter.BitmapPainter
import androidx.compose.ui.graphics.painter.ColorPainter
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import coil3.request.ImageRequest
import coil3.request.crossfade
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.CardKind
import io.github.lgpy.tabbyfin.pages.settings.rememberDeviceSettings

/** A poster's and a wide picture's shape. */
const val POSTER = 2f / 3
const val LANDSCAPE = 16f / 9

/** A picture from the server, over its blurhash while it loads. It's decoration: what it's of is written by it. */
@Composable
fun Picture(url: String?, modifier: Modifier = Modifier, blurHash: String? = null, scale: ContentScale = ContentScale.Crop) {
    val ground = look.insetHover
    val waiting = remember(blurHash, ground) {
        blurHash?.let(::blurHashImage)?.let(::BitmapPainter) ?: ColorPainter(ground)
    }
    val context = LocalContext.current
    val fades = !look.still
    // Without a picture the ground is all there is, and the image keeps the one it started with:
    // it starts again when the theme changes.
    key(ground.takeIf { url == null }) {
        AsyncImage(
            model = remember(url, fades) { ImageRequest.Builder(context).data(url).crossfade(fades).build() },
            contentDescription = null,
            modifier = modifier,
            placeholder = waiting,
            error = waiting,
            fallback = waiting,
            contentScale = scale,
        )
    }
}

/** An item's picture with what it says of the item: watched, how far, how many are left. */
@Composable
fun CardPicture(card: Card, landscape: Boolean, modifier: Modifier = Modifier) {
    val look = look
    val hidden = card.spoiler && rememberDeviceSettings().hideSpoilers
    Box(modifier.aspectRatio(if (landscape) LANDSCAPE else POSTER).clip(Shapes.card)) {
        val url = when {
            hidden -> null
            landscape -> card.landscape ?: card.backdrop ?: card.poster
            else -> card.poster
        }
        Picture(url, Modifier.fillMaxSize(), card.blurHash.takeUnless { landscape || hidden })
        if (url == null) {
            Icon(card.kind.icon, null, Modifier.align(Alignment.Center).size(32.dp), tint = look.inkMuted)
        }
        val badge = Modifier.align(Alignment.TopEnd).padding(6.dp)
        if (card.watched) {
            WatchedMark(badge)
        } else if (card.unwatched > 0u) {
            Text(
                card.unwatched.toString(),
                badge.clip(CircleShape).background(Look.PictureBrand).padding(horizontal = 8.dp, vertical = 3.dp),
                color = Look.Dark.brandForeground,
                style = Type.xs,
                fontWeight = FontWeight.SemiBold,
            )
        }
        card.progress?.let { ProgressLine(it, Modifier.align(Alignment.BottomCenter).padding(8.dp)) }
    }
}

/** The tick on the picture of something watched. */
@Composable
fun WatchedMark(modifier: Modifier = Modifier) {
    Box(modifier.size(22.dp).clip(CircleShape).background(Look.PictureBrand), contentAlignment = Alignment.Center) {
        Icon(Icons.Check, stringResource(R.string.item_watched), Modifier.size(16.dp), tint = Look.Dark.brandForeground)
    }
}

/** How far along something is, on a picture. */
@Composable
fun ProgressLine(progress: Float, modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth().height(4.dp).clip(CircleShape).background(Look.PictureTrack)) {
        Box(Modifier.fillMaxWidth(progress.coerceIn(0f, 1f)).height(4.dp).clip(CircleShape).background(Look.PictureBrand))
    }
}

/** An item: its picture, its title and a line under it. A long press opens its menu. */
@Composable
fun ItemCard(
    card: Card,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    landscape: Boolean = false,
    onMenu: (() -> Unit)? = null,
    /** The remote came onto it. */
    onFocus: (() -> Unit)? = null,
) {
    val focus = remember { Focus() }
    val told by rememberUpdatedState(onFocus)
    LaunchedEffect(focus.on) { if (focus.on) told?.invoke() }
    Column(
        modifier.watches(focus).remembersFocus(card.id).combinedClickable(role = Role.Button, onLongClick = onMenu, onClick = onClick),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        CardPicture(card, landscape, Modifier.fillMaxWidth().padding(bottom = if (tv) 14.dp else 4.dp).ring(focus, Shapes.card, grows = true))
        Text(card.title, style = Type.sm, maxLines = 1, overflow = TextOverflow.Ellipsis)
        val line = listOf(card.line, card.left.takeIf { landscape }).filterNot { it.isNullOrEmpty() }.joinToString(" · ")
        Text(line, color = look.inkMuted, style = Type.xs, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** A row's or a section's title; with [onClick] it leads somewhere and says so. */
@Composable
fun Heading(text: String, modifier: Modifier = Modifier, onClick: (() -> Unit)? = null) {
    Row(
        modifier
            .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
            .padding(horizontal = Side)
            .heightIn(min = if (onClick != null) 48.dp else 32.dp)
            .semantics(mergeDescendants = true) { heading() },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(text, style = Type.xl, fontWeight = FontWeight.SemiBold)
        if (onClick != null) Icon(Icons.ChevronRight, null, tint = look.inkMuted)
    }
}

/** A titled row that scrolls sideways. */
@Composable
fun ShelfRow(
    title: String,
    modifier: Modifier = Modifier,
    onTitle: (() -> Unit)? = null,
    state: LazyListState = rememberLazyListState(),
    content: LazyListScope.() -> Unit,
) {
    Column(modifier) {
        Heading(title, onClick = onTitle)
        LazyRow(
            state = state,
            // On a television what the remote is on grows.
            contentPadding = PaddingValues(horizontal = Side, vertical = if (tv) 12.dp else 6.dp),
            horizontalArrangement = Arrangement.spacedBy(Gap),
            content = content,
        )
    }
}

/** A titled row of items' cards. */
@Composable
fun CardShelf(
    title: String,
    cards: List<Card>,
    onOpen: (Card) -> Unit,
    modifier: Modifier = Modifier,
    landscape: Boolean = false,
    onMenu: ((Card) -> Unit)? = null,
    onTitle: (() -> Unit)? = null,
    onFocus: ((Card) -> Unit)? = null,
) {
    val once = remember(cards) { cards.distinctBy { it.id } }
    ShelfRow(title, modifier, onTitle) {
        items(once, key = { it.id }) { card ->
            ItemCard(
                card,
                onClick = { onOpen(card) },
                modifier = Modifier.width(cardWidth(landscape)),
                landscape = landscape,
                onMenu = onMenu?.let { { it(card) } },
                onFocus = onFocus?.let { { it(card) } },
            )
        }
    }
}

val CardKind.icon
    get() = when (this) {
        CardKind.SERIES, CardKind.SEASON, CardKind.EPISODE -> Icons.Tv
        CardKind.PERSON -> Icons.Person
        CardKind.COLLECTION -> Icons.Layers
        CardKind.PLAYLIST -> Icons.PlaylistPlay
        CardKind.FOLDER -> Icons.Folder
        CardKind.MOVIE, CardKind.OTHER -> Icons.Movie
    }
