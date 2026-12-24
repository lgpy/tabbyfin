package io.github.lgpy.tabbyfin.pages

import io.github.lgpy.tabbyfin.ui.wide
import io.github.lgpy.tabbyfin.ui.Lead
import io.github.lgpy.tabbyfin.ui.LeadRow
import io.github.lgpy.tabbyfin.topRoom
import io.github.lgpy.tabbyfin.bridge.HomePage as HomePageData
import io.github.lgpy.tabbyfin.ui.tv
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Route
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.LibraryInfo
import io.github.lgpy.tabbyfin.load
import io.github.lgpy.tabbyfin.pageEnd
import io.github.lgpy.tabbyfin.ui.CardShelf
import io.github.lgpy.tabbyfin.ui.Empty
import io.github.lgpy.tabbyfin.ui.Failed
import io.github.lgpy.tabbyfin.ui.Loading
import io.github.lgpy.tabbyfin.ui.TurningHero

/** A phone's Home: what to carry on with, help choosing, then what's new. */
@Composable
private fun PhoneHome(page: HomePageData, play: (Card) -> Unit, onMenu: (Card) -> Unit) {
    val navigator = LocalNavigator.current
    val watching = page.shelves.firstOrNull { it.landscape }?.cards.orEmpty()
    // With nothing under way it's one thing that hasn't been seen.
    val lead = watching.ifEmpty { listOfNotNull(page.hero.firstOrNull { it.playable && !it.watched } ?: page.hero.firstOrNull()) }
    val unseen = stringResource(R.string.home_never_watched)
    LazyColumn(
        Modifier.fillMaxSize(),
        contentPadding = PaddingValues(top = topRoom() + 4.dp, bottom = pageEnd()),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        if (lead.isNotEmpty()) {
            item("lead") {
                Lead(
                    lead,
                    { card -> if (watching.isEmpty() && !card.watched) listOf(card.line, unseen).filter { it.isNotEmpty() }.joinToString(" \u00b7 ") else card.line },
                    play,
                    navigator::open,
                    onMenu,
                )
            }
        }
        item("pick") {
            LeadRow(stringResource(R.string.home_pick), stringResource(R.string.home_pick_note), { navigator.open(Route.Pick) })
        }
        // Two libraries can share a name.
        itemsIndexed(page.shelves.filterNot { it.landscape }, key = { index, shelf -> "$index ${shelf.title}" }) { _, shelf ->
            CardShelf(
                shelf.title,
                shelf.cards,
                onOpen = navigator::open,
                onMenu = onMenu,
                onTitle = shelf.library?.let { { navigator.open(Route.LibraryTab(it)) } },
            )
        }
    }
}

/** What's under way and what's new, headed by a few items taking turns. */
@Composable
fun HomePage(onLibraries: (List<LibraryInfo>) -> Unit) {
    val navigator = LocalNavigator.current
    val play = rememberPlay()
    val home = load("home") { home() }
    val page = home.value
    LaunchedEffect(page) { page?.let { onLibraries(it.libraries) } }
    var menu by remember { mutableStateOf<Card?>(null) }
    when {
        page == null -> home.problem?.let { Failed(it, home::retry) } ?: Loading()
        page.shelves.isEmpty() -> Empty(stringResource(R.string.library_empty))
        tv -> TvHome(page) { menu = it }
        !wide -> PhoneHome(page, play) { menu = it }
        else -> LazyColumn(
            Modifier.fillMaxSize(),
            contentPadding = PaddingValues(bottom = pageEnd()),
            verticalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            if (page.hero.isNotEmpty()) item("hero") { TurningHero(page.hero, play, navigator::open) }
            // Two libraries can share a name.
            itemsIndexed(page.shelves, key = { index, shelf -> "$index ${shelf.title}" }) { _, shelf ->
                CardShelf(
                    shelf.title,
                    shelf.cards,
                    // What's under way plays; the rest opens on its page.
                    onOpen = if (shelf.landscape) play else navigator::open,
                    landscape = shelf.landscape,
                    onMenu = { menu = it },
                    onTitle = shelf.library?.let { { navigator.open(Route.LibraryTab(it)) } },
                )
            }
        }
    }
    menu?.let { ItemMenu(it) { menu = null } }
}
