package io.github.lgpy.tabbyfin.pages

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.material3.minimumInteractiveComponentSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.load
import io.github.lgpy.tabbyfin.pageEnd
import io.github.lgpy.tabbyfin.ui.Avatar
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Failed
import io.github.lgpy.tabbyfin.ui.Heading
import io.github.lgpy.tabbyfin.ui.ItemCard
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.Loading
import io.github.lgpy.tabbyfin.ui.POSTER
import io.github.lgpy.tabbyfin.ui.Picture
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.ui.Spinner
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.cardWidth
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.launch

/** A band's height, the fade into the page, and how far the portrait rises over it. */
private val BandHeight = 220.dp
private val BandFade = 110.dp
private val PortraitRise = 110.dp

/** Someone, and what they're in. */
@Composable
fun PersonPage(id: String) {
    val signed = LocalSigned.current
    val navigator = LocalNavigator.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val person = load("person:" + id) { person(id) }
    val page = person.value
    var works by remember(page) { mutableStateOf(page?.works ?: emptyList()) }
    var total by remember(page) { mutableStateOf(page?.worksTotal ?: 0u) }
    var loadingMore by remember(id) { mutableStateOf(false) }
    var worksNotice by remember(id) { mutableStateOf<String?>(null) }
    var bioOpen by rememberSaveable(id) { mutableStateOf(false) }
    var bioCut by remember(id) { mutableStateOf(false) }
    var menu by remember { mutableStateOf<Card?>(null) }

    LaunchedEffect(page) {
        worksNotice = null
        loadingMore = false
    }

    if (page == null) {
        person.problem?.let { Failed(it, person::retry) } ?: Loading()
        return
    }

    val look = look
    val hasMore = works.size.toUInt() < total

    fun loadMore() {
        if (loadingMore) return
        loadingMore = true
        worksNotice = null
        scope.launch {
            try {
                val next = signed.live.personWorks(id, works.size.toUInt())
                val known = works.map { it.id }.toHashSet()
                val added = next.cards.filterNot { it.id in known }
                works = works + added
                total = if (added.isEmpty()) works.size.toUInt() else maxOf(total, maxOf(next.total, works.size.toUInt()))
            } catch (error: BridgeException) {
                worksNotice = context.getString(R.string.page_parts_failed, error.words(context))
            } finally {
                loadingMore = false
            }
        }
    }

    fun retry() {
        worksNotice = null
        loadingMore = false
        person.retry()
    }

    val notice = when {
        person.problem != null -> stringResource(R.string.page_refresh_failed, person.problem ?: "")
        page.worksProblem != null -> stringResource(R.string.page_parts_failed, page.worksProblem!!.words(context))
        worksNotice != null -> worksNotice
        else -> null
    }

    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(bottom = pageEnd())) {
        Box(Modifier.fillMaxWidth()) {
            Box(Modifier.fillMaxWidth().height(BandHeight)) {
                page.band?.let { Picture(it, Modifier.fillMaxSize()) }
                if (page.band != null) {
                    Box(Modifier.fillMaxSize().background(look.backdropTop.copy(alpha = 0.55f)))
                }
                Box(
                    Modifier.fillMaxWidth().height(BandFade).align(Alignment.TopCenter).background(
                        Brush.verticalGradient(
                            listOf(look.backdropTop.copy(alpha = 0.7f), look.backdropTop.copy(alpha = 0f)),
                        ),
                    ),
                )
                Box(
                    Modifier.fillMaxWidth().height(BandFade).align(Alignment.BottomCenter).background(
                        Brush.verticalGradient(
                            listOf(look.backdropTop.copy(alpha = 0f), look.backdropTop),
                        ),
                    ),
                )
            }
            Column(Modifier.fillMaxWidth().padding(top = PortraitRise, start = Side, end = Side)) {
                Row(verticalAlignment = Alignment.Top) {
                    Avatar(
                        page.picture,
                        page.initials,
                        page.avatar.toInt(),
                        Modifier.size(110.dp, 165.dp).shadow(6.dp, Shapes.card),
                        Shapes.card,
                        Type.xxl,
                    )
                    Column(Modifier.weight(1f).padding(start = 16.dp, top = 64.dp)) {
                        Text(
                            page.name,
                            Modifier.semantics { heading() },
                            style = Type.xxl,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                        if (page.facts.isNotEmpty()) {
                            Text(
                                page.facts,
                                Modifier.padding(top = 6.dp),
                                color = look.inkMuted,
                                style = Type.sm,
                                maxLines = 3,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
                val biography = page.biography
                if (!biography.isNullOrEmpty()) {
                    Text(
                        biography,
                        Modifier.padding(top = 20.dp),
                        color = look.ink,
                        style = Type.base,
                        maxLines = if (bioOpen) Int.MAX_VALUE else 5,
                        overflow = TextOverflow.Ellipsis,
                        onTextLayout = { layout ->
                            if (!bioOpen) {
                                val cut = layout.hasVisualOverflow
                                if (cut != bioCut) bioCut = cut
                            }
                        },
                    )
                    if (bioOpen || bioCut) {
                        Box(
                            Modifier
                                .padding(top = 4.dp)
                                .minimumInteractiveComponentSize()
                                .focusRing(Shapes.control)
                                .clip(Shapes.control)
                                .clickable(role = Role.Button) { bioOpen = !bioOpen }
                                .padding(horizontal = 4.dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                stringResource(if (bioOpen) R.string.item_less else R.string.item_more),
                                color = look.brand,
                                style = Type.sm,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }
                }
            }
        }
        if (notice != null) {
            Row(
                Modifier.fillMaxWidth().padding(horizontal = Side, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(
                    notice,
                    Modifier
                        .weight(1f)
                        .clip(Shapes.control)
                        .background(look.surface)
                        .border(1.dp, look.surfaceBorder, Shapes.control)
                        .padding(12.dp),
                    color = look.danger,
                    style = Type.sm,
                )
                Button(stringResource(R.string.widget_retry), { retry() }, kind = Kind.Quiet)
            }
        }
        if (works.isNotEmpty()) {
            Spacer(Modifier.height(28.dp))
            val title = if (hasMore) {
                stringResource(R.string.person_in_library_of, works.size.toString(), total.toString())
            } else {
                stringResource(R.string.person_in_library, total.toString())
            }
            Heading(title)
            Spacer(Modifier.height(12.dp))
            LazyRow(
                Modifier.fillMaxWidth(),
                contentPadding = PaddingValues(horizontal = Side),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                items(works, key = { it.id }) { work ->
                    ItemCard(
                        work,
                        onClick = { navigator.open(work) },
                        modifier = Modifier.width(cardWidth(false)),
                        onMenu = { menu = work },
                    )
                }
                if (hasMore) {
                    item(key = "show-more") {
                        ShowMoreTile(loadingMore, { loadMore() })
                    }
                }
            }
            Spacer(Modifier.height(32.dp))
        }
    }
    menu?.let { ItemMenu(it) { menu = null } }
}

/** The *Show more* tile at the end of the works: asks for the next page of their works. */
@Composable
private fun ShowMoreTile(loading: Boolean, onClick: () -> Unit) {
    val look = look
    val label = stringResource(R.string.item_show_more)
    Column(Modifier.width(cardWidth(false))) {
        Box(
            Modifier
                .fillMaxWidth()
                .aspectRatio(POSTER)
                .focusRing(Shapes.card)
                .clip(Shapes.card)
                .background(look.insetHover)
                .clickable(enabled = !loading, role = Role.Button, onClick = onClick)
                .semantics { contentDescription = label },
            contentAlignment = Alignment.Center,
        ) {
            if (loading) {
                Spinner()
            } else {
                Text(
                    label,
                    Modifier.padding(8.dp),
                    color = look.ink,
                    style = Type.xs,
                    textAlign = TextAlign.Center,
                )
            }
        }
        Spacer(Modifier.height(4.dp))
        Spacer(Modifier.height(34.dp))
    }
}
