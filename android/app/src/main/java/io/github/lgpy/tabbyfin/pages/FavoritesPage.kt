package io.github.lgpy.tabbyfin.pages

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items as gridItems
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.material3.Text
import androidx.compose.material3.minimumInteractiveComponentSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.FavoritesKind
import io.github.lgpy.tabbyfin.bridge.FavoritesQuery
import io.github.lgpy.tabbyfin.bridge.FavoritesShelf
import io.github.lgpy.tabbyfin.load
import io.github.lgpy.tabbyfin.pageEnd
import io.github.lgpy.tabbyfin.pages.library.SortRow
import io.github.lgpy.tabbyfin.topRoom
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Empty
import io.github.lgpy.tabbyfin.ui.Failed
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.ItemCard
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.Loading
import io.github.lgpy.tabbyfin.ui.Pill
import io.github.lgpy.tabbyfin.ui.Pulls
import io.github.lgpy.tabbyfin.ui.pullable
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Sheet
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Spinner
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.cardWidth
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.ui.posterMin
import io.github.lgpy.tabbyfin.words
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.first

/** What the user marked: a shelf for each kind, and each kind's own grid. */
@Composable
fun FavoritesPage() {
    val navigator = LocalNavigator.current
    val signed = LocalSigned.current
    var openKindName by rememberSaveable { mutableStateOf<String?>(null) }
    val openKind = openKindName?.let { name -> FavoritesKind.values().firstOrNull { it.name == name } }
    BackHandler(enabled = openKind != null) { openKindName = null }
    if (openKind != null) {
        FavoritesOfKind(openKind, onBack = { openKindName = null })
        return
    }
    val favorites = load("favorites") { favorites() }
    val page = favorites.value
    var menu by remember { mutableStateOf<Card?>(null) }
    when {
        page == null -> favorites.problem?.let { Failed(it, favorites::retry) } ?: Loading()
        page.shelves.isEmpty() -> Pulls(favorites::refresh) { Empty(stringResource(R.string.favorites_empty), Modifier.pullable()) }
        else -> {
            val look = look
            Pulls(favorites::refresh) {
                LazyColumn(
                    Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(top = topRoom(), bottom = pageEnd()),
                    verticalArrangement = Arrangement.spacedBy(20.dp),
                ) {
                    item(key = "title") {
                        Column(Modifier.padding(horizontal = Side).padding(top = 8.dp)) {
                            Text(stringResource(R.string.home_favorites), style = Type.title)
                            if (page.summary.isNotEmpty()) {
                                Text(
                                    page.summary,
                                    Modifier.padding(top = 3.dp),
                                    color = look.inkMuted,
                                    style = Type.sm,
                                )
                            }
                        }
                    }
                    items(page.shelves, key = { it.kind.name }) { shelf ->
                        ShelfRow(
                            shelf,
                            onOpen = { navigator.open(it) },
                            onSeeAll = { openKindName = shelf.kind.name },
                            onMenu = { menu = it },
                        )
                    }
                }
            }
        }
    }
    menu?.let { ItemMenu(it) { menu = null } }
}

@Composable
private fun ShelfRow(
    shelf: FavoritesShelf,
    onOpen: (Card) -> Unit,
    onSeeAll: () -> Unit,
    onMenu: (Card) -> Unit,
) {
    val look = look
    val seeAllLabel = stringResource(
        when (shelf.kind) {
            FavoritesKind.FILMS -> R.string.favorites_see_all_films
            FavoritesKind.SHOWS -> R.string.favorites_see_all_shows
            FavoritesKind.EPISODES -> R.string.favorites_see_all_episodes
        },
    )
    val landscape = shelf.kind != FavoritesKind.FILMS
    Column {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = Side),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(shelf.title, Modifier.weight(1f), style = Type.xl, fontWeight = FontWeight.SemiBold)
            Box(
                Modifier
                    .minimumInteractiveComponentSize()
                    .focusRing(Shapes.control)
                    .clip(Shapes.control)
                    .clickable(role = Role.Button, onClick = onSeeAll)
                    .semantics(mergeDescendants = true) { contentDescription = seeAllLabel }
                    .padding(horizontal = 4.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    stringResource(R.string.favorites_see_all),
                    color = look.brand,
                    style = Type.sm,
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }
        Spacer(Modifier.height(12.dp))
        LazyRow(
            Modifier.fillMaxWidth(),
            contentPadding = PaddingValues(horizontal = Side),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            items(shelf.cards, key = { it.id }) { card ->
                ItemCard(
                    card,
                    onClick = { onOpen(card) },
                    modifier = Modifier.width(cardWidth(landscape)),
                    landscape = landscape,
                    onMenu = { onMenu(card) },
                )
            }
        }
    }
}

private enum class FavoritesSheet { Sort, Progress }

/** One kind's favorites: a paged grid, sorted and filtered as its remembered view says. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun FavoritesOfKind(kind: FavoritesKind, onBack: () -> Unit) {
    val signed = LocalSigned.current
    val navigator = LocalNavigator.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val marks by signed.userData.collectAsStateWithLifecycle()
    val viewLoad = load("favorites-view:" + kind.name, live = false) { favoritesView(kind) }
    val view = viewLoad.value
    var query by remember(kind) { mutableStateOf<FavoritesQuery?>(null) }
    var cards by remember(kind) { mutableStateOf<List<Card>>(emptyList()) }
    var total by remember(kind) { mutableStateOf(0u) }
    var title by remember(kind) { mutableStateOf("") }
    var countText by remember(kind) { mutableStateOf("") }
    var problem by remember(kind) { mutableStateOf<String?>(null) }
    var moreProblem by remember(kind) { mutableStateOf<String?>(null) }
    var loading by remember(kind) { mutableStateOf(true) }
    var loadingMore by remember(kind) { mutableStateOf(false) }
    var reloadKey by remember(kind) { mutableIntStateOf(0) }
    var reloaded by remember(kind) { mutableIntStateOf(0) }
    /** What the cards on screen answer. */
    var answered by remember(kind) { mutableStateOf<FavoritesQuery?>(null) }
    var moreRetry by remember(kind) { mutableIntStateOf(0) }
    var sheet by remember { mutableStateOf<FavoritesSheet?>(null) }
    var menu by remember { mutableStateOf<Card?>(null) }
    val gridState = rememberLazyGridState()

    LaunchedEffect(view) {
        val loaded = view ?: return@LaunchedEffect
        if (query == null) {
            query = FavoritesQuery(
                loaded.query.kind,
                loaded.query.sort,
                loaded.query.descending,
                loaded.query.progress,
            )
            title = loaded.title
        }
    }

    fun saveQuery(next: FavoritesQuery) {
        query = next
        scope.launch {
            try {
                signed.live.favoritesSaveView(next)
            } catch (_: BridgeException) {
            }
        }
    }

    LaunchedEffect(query, marks, reloadKey) {
        val current = query ?: return@LaunchedEffect
        loading = true
        problem = null
        try {
            val before = if (answered == current) cards.size else 0
            var last = signed.live.favoritesOf(current, 0u)
            val found = last.cards.toMutableList()
            // As many as there were, so the grid stays where it was scrolled to.
            while (found.size < before && found.size.toUInt() < last.total) {
                last = signed.live.favoritesOf(current, found.size.toUInt())
                val known = found.map { it.id }.toHashSet()
                if (!found.addAll(last.cards.filterNot { it.id in known })) break
            }
            cards = found
            answered = current
            total = last.total
            title = last.title
            countText = last.count
            moreProblem = null
        } catch (error: BridgeException) {
            problem = error.words(context)
        } finally {
            loading = false
        }
        reloaded = reloadKey
    }
    val reload: suspend () -> String? = {
        val mine = ++reloadKey
        snapshotFlow { reloaded }.first { it >= mine }
        problem
    }

    LaunchedEffect(gridState, query, cards.size, total, loading, problem, marks, moreRetry) {
        val current = query ?: return@LaunchedEffect
        if (loading || problem != null || cards.size.toUInt() >= total) return@LaunchedEffect
        snapshotFlow { gridState.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: -1 }.collect { last ->
            if (last >= cards.size - 6 && cards.size.toUInt() < total && !loadingMore && !loading) {
                loadingMore = true
                moreProblem = null
                try {
                    val page = signed.live.favoritesOf(current, cards.size.toUInt())
                    val known = cards.map { it.id }.toHashSet()
                    val added = page.cards.filterNot { it.id in known }
                    cards = cards + added
                    total = if (added.isEmpty()) cards.size.toUInt() else maxOf(total, maxOf(page.total, cards.size.toUInt()))
                    title = page.title
                    countText = page.count
                } catch (error: BridgeException) {
                    moreProblem = error.words(context)
                } finally {
                    loadingMore = false
                }
            }
        }
    }

    val look = look
    if (view == null) {
        viewLoad.problem?.let { Failed(it, viewLoad::retry) } ?: Loading()
        return
    }
    val current = query
    val sorts = view.sorts
    val progressChoices = view.progressOptions
    val sortLabel = sorts.firstOrNull { it.key == current?.sort }?.label ?: current?.sort.orEmpty()
    val progressLabel = progressChoices.firstOrNull { it.key == current?.progress }?.label ?: current?.progress.orEmpty()

    Column(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxWidth().padding(top = topRoom()).padding(horizontal = Side)) {
            Row(
                Modifier.fillMaxWidth().heightIn(min = 48.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                RoundButton(Icons.ArrowBack, stringResource(R.string.shell_back), onBack)
                Column(Modifier.weight(1f).padding(start = 8.dp)) {
                    Text(
                        title.ifEmpty { view.title },
                        style = Type.title,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (countText.isNotEmpty()) {
                        Text(countText, color = look.inkMuted, style = Type.sm)
                    }
                }
            }
            Spacer(Modifier.height(8.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Pill(
                    stringResource(R.string.library_sort_pill, sortLabel),
                    chosen = false,
                    onClick = { sheet = FavoritesSheet.Sort },
                    trailing = Icons.ArrowDropDown,
                    enabled = current != null,
                )
                Pill(
                    progressLabel,
                    chosen = false,
                    onClick = { sheet = FavoritesSheet.Progress },
                    trailing = Icons.ArrowDropDown,
                    enabled = current != null,
                )
            }
            Spacer(Modifier.height(8.dp))
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            Pulls(reload) {
                when {
                    current == null || (cards.isEmpty() && loading) -> Loading()
                    cards.isEmpty() && problem != null -> Failed(problem ?: "", {
                        problem = null
                        reloadKey++
                    })
                    cards.isEmpty() && !loading && problem == null && total == 0u ->
                        Empty(stringResource(R.string.favorites_empty), Modifier.pullable())
                    else -> LazyVerticalGrid(
                        columns = GridCells.Adaptive(minSize = posterMin),
                        modifier = Modifier.fillMaxSize(),
                        state = gridState,
                        contentPadding = PaddingValues(start = Side, end = Side, top = 8.dp, bottom = pageEnd()),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        gridItems(cards, key = { it.id }) { card ->
                            ItemCard(
                                card,
                                onClick = { navigator.open(card) },
                                modifier = Modifier.fillMaxWidth(),
                                onMenu = { menu = card },
                            )
                        }
                        if (loadingMore) {
                            item(span = { GridItemSpan(maxLineSpan) }, key = "loading-more") {
                                Box(Modifier.fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) {
                                    Spinner()
                                }
                            }
                        }
                        if (problem != null && cards.isNotEmpty()) {
                            item(span = { GridItemSpan(maxLineSpan) }, key = "reload-problem") {
                                MessageLine(problem ?: "", onRetry = {
                                    problem = null
                                    reloadKey++
                                })
                            }
                        }
                        if (moreProblem != null) {
                            item(span = { GridItemSpan(maxLineSpan) }, key = "more-problem") {
                                MessageLine(moreProblem ?: "", onRetry = {
                                    moreProblem = null
                                    moreRetry++
                                })
                            }
                        }
                    }
                }
            }
        }
    }

    when (sheet) {
        FavoritesSheet.Sort -> Sheet(stringResource(R.string.library_filter_sort), { sheet = null }) {
            for (choice in sorts) {
                val chosen = current?.sort == choice.key
                SortRow(choice.key, choice.label, chosen, current?.descending == true) {
                    val active = current ?: return@SortRow
                    val descending = if (chosen) !active.descending else choice.descending
                    saveQuery(FavoritesQuery(active.kind, choice.key, descending, active.progress))
                }
            }
        }
        FavoritesSheet.Progress -> Sheet(stringResource(R.string.library_filter_progress), { sheet = null }) {
            for (choice in progressChoices) {
                ListRow(
                    choice.label,
                    {
                        val active = current ?: return@ListRow
                        saveQuery(FavoritesQuery(active.kind, active.sort, active.descending, choice.key))
                        sheet = null
                    },
                    chosen = current?.progress == choice.key,
                )
            }
        }
        null -> Unit
    }
    menu?.let { item -> ItemMenu(item) { menu = null } }
}

@Composable
private fun MessageLine(problem: String, onRetry: () -> Unit) {
    val look = look
    Row(
        Modifier.fillMaxWidth().padding(horizontal = Side, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(problem, Modifier.weight(1f), color = look.danger, style = Type.sm)
        Button(stringResource(R.string.widget_retry), onRetry, kind = Kind.Quiet)
    }
}
