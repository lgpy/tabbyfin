package io.github.lgpy.tabbyfin.pages

import io.github.lgpy.tabbyfin.ui.wide
import io.github.lgpy.tabbyfin.topRoom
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
import io.github.lgpy.tabbyfin.ui.Pulls
import io.github.lgpy.tabbyfin.ui.pullable
import io.github.lgpy.tabbyfin.ui.TurningHero

/** What's under way and what's new, headed by a few items taking turns: on a phone, ones not watched yet. */
@Composable
fun HomePage(onLibraries: (List<LibraryInfo>) -> Unit) {
    val navigator = LocalNavigator.current
    val play = rememberPlay()
    val home = load("home") { home() }
    val page = home.value
    LaunchedEffect(page) { page?.let { onLibraries(it.libraries) } }
    val hero = (if (wide) page?.hero else page?.unwatched).orEmpty()
    // The hero runs up under the status bar. Without one the shelves start below it.
    val top = if (wide || hero.isNotEmpty()) 0.dp else topRoom() + 4.dp
    var menu by remember { mutableStateOf<Card?>(null) }
    when {
        page == null -> home.problem?.let { Failed(it, home::retry) } ?: Loading()
        page.shelves.isEmpty() -> Pulls(home::refresh) { Empty(stringResource(R.string.library_empty), Modifier.pullable()) }
        tv -> TvHome(page) { menu = it }
        else -> Pulls(home::refresh) {
            LazyColumn(
                Modifier.fillMaxSize(),
                contentPadding = PaddingValues(top = top, bottom = pageEnd()),
                verticalArrangement = Arrangement.spacedBy(20.dp),
            ) {
                if (hero.isNotEmpty()) item("hero") { TurningHero(hero, play, navigator::open) }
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
    }
    menu?.let { ItemMenu(it) { menu = null } }
}
