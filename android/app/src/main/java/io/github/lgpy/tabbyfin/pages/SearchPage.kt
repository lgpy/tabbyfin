package io.github.lgpy.tabbyfin.pages

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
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
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Route
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.SearchKind
import io.github.lgpy.tabbyfin.bridge.SearchKindCount
import io.github.lgpy.tabbyfin.bridge.SearchPerson
import io.github.lgpy.tabbyfin.bridge.SearchResults
import io.github.lgpy.tabbyfin.load
import io.github.lgpy.tabbyfin.pageEnd
import io.github.lgpy.tabbyfin.topRoom
import io.github.lgpy.tabbyfin.ui.Empty
import io.github.lgpy.tabbyfin.ui.Failed
import io.github.lgpy.tabbyfin.ui.Heading
import io.github.lgpy.tabbyfin.ui.ItemCard
import io.github.lgpy.tabbyfin.ui.Loading
import io.github.lgpy.tabbyfin.ui.Message
import io.github.lgpy.tabbyfin.ui.PersonCard
import io.github.lgpy.tabbyfin.ui.Pill
import io.github.lgpy.tabbyfin.ui.SearchField
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.cardWidth
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.ui.posterMin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** How long the field has to be still before the search goes out. */
private const val DEBOUNCE_MS = 300L
/** The narrowest a poster may be before another goes beside it, and the gap between posters. */
private val PosterGap = 14.dp

/** Looking for something: recent searches and what's new, or results by kind. */
@OptIn(ExperimentalLayoutApi::class, ExperimentalComposeUiApi::class)
@Composable
fun SearchPage() {
    val signed = LocalSigned.current
    val navigator = LocalNavigator.current
    val scope = rememberCoroutineScope()
    val keyboard = LocalSoftwareKeyboardController.current
    val focusRequester = remember { FocusRequester() }
    var term by rememberSaveable { mutableStateOf("") }
    var settled by rememberSaveable { mutableStateOf("") }
    var kindName by rememberSaveable { mutableStateOf(SearchKind.ALL.name) }
    var recent by rememberSaveable { mutableStateOf<List<String>>(emptyList()) }
    var recentSeeded by rememberSaveable { mutableStateOf(false) }
    var menu by remember { mutableStateOf<Card?>(null) }
    val trimmed = term.trim()

    LaunchedEffect(Unit) {
        focusRequester.requestFocus()
        keyboard?.show()
    }
    LaunchedEffect(trimmed) {
        kindName = SearchKind.ALL.name
        if (trimmed.isEmpty()) {
            settled = ""
        } else if (trimmed != settled) {
            delay(DEBOUNCE_MS)
            settled = trimmed
        }
    }

    val recentLoad = load("search-recent", live = false) { recentSearches() }
    val latestLoad = load("search-latest", live = false) { searchLatest() }
    val foundLoad = load("search:" + settled, live = false) { search(settled) }

    LaunchedEffect(recentLoad.value) {
        val start = recentLoad.value
        if (!recentSeeded && start != null) {
            recent = start
            recentSeeded = true
        }
    }

    fun rememberTerm() {
        val text = trimmed
        if (text.isEmpty()) return
        scope.launch {
            try {
                recent = signed.live.rememberSearch(text)
                recentSeeded = true
            } catch (_: BridgeException) {
            }
        }
    }

    fun openResult(route: Route) {
        val text = trimmed
        scope.launch {
            if (text.isNotEmpty()) {
                try {
                    recent = signed.live.rememberSearch(text)
                    recentSeeded = true
                } catch (_: BridgeException) {
                }
            }
            navigator.open(route)
        }
    }

    fun clearRecent() {
        scope.launch {
            try {
                recent = signed.live.clearRecentSearches()
                recentSeeded = true
            } catch (_: BridgeException) {
            }
        }
    }

    fun runRecent(text: String) {
        term = text
        settled = text.trim()
        kindName = SearchKind.ALL.name
        focusRequester.requestFocus()
    }

    Column(Modifier.fillMaxSize().imePadding()) {
        Box(Modifier.fillMaxWidth().padding(top = topRoom()).padding(horizontal = Side, vertical = 8.dp)) {
            SearchField(
                value = term,
                onChange = { term = it },
                label = stringResource(R.string.search_title),
                hint = stringResource(R.string.search_field_hint),
                clearLabel = stringResource(R.string.library_clear),
                modifier = Modifier.fillMaxWidth(),
                focusRequester = focusRequester,
                onSearch = { rememberTerm() },
            )
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            val found = foundLoad.value
            when {
                trimmed.isEmpty() -> {
                    val latest = latestLoad.value
                    if (latest == null && latestLoad.problem != null && recent.isEmpty()) {
                        Failed(latestLoad.problem ?: "", latestLoad::retry)
                    } else if (recent.isEmpty() && latest == null) {
                        Loading()
                    } else if (recent.isEmpty() && latest != null && latest.isEmpty()) {
                        Message(stringResource(R.string.search_type_to_search)) {}
                    } else {
                        BoxWithConstraints(Modifier.fillMaxSize()) {
                            val columns = posterColumns(maxWidth)
                            DiscoveryContent(
                                recent,
                                latest,
                                columns,
                                onRecent = { runRecent(it) },
                                onClear = { clearRecent() },
                                onOpen = { card -> openResult(Route.Item(card.id)) },
                                onMenu = { menu = it },
                            )
                        }
                    }
                }
                trimmed != settled || (found == null && foundLoad.problem == null) -> Loading()
                found == null -> Failed(foundLoad.problem ?: "", foundLoad::retry)
                found.kinds.firstOrNull { it.kind == SearchKind.ALL }?.count == 0u ->
                    Empty(stringResource(R.string.search_no_results))
                else -> {
                    val chosen = SearchKind.values().firstOrNull { it.name == kindName } ?: SearchKind.ALL
                    val shown = remember(found, chosen) { signed.live.settleSearchKind(chosen, found.kinds) }
                    BoxWithConstraints(Modifier.fillMaxSize()) {
                        val columns = posterColumns(maxWidth)
                        ResultsContent(
                            found,
                            columns,
                            shown,
                            onChoose = { kindName = it.name },
                            onOpen = { card -> openResult(Route.Item(card.id)) },
                            onMenu = { menu = it },
                            onPerson = { person -> openResult(Route.Person(person.id)) },
                        )
                    }
                }
            }
        }
    }
    menu?.let { ItemMenu(it) { menu = null } }
}

/** How many posters fit a page [width] wide at the phone's margins. */
@Composable
private fun posterColumns(width: Dp): Int {
    val inner = (width - Side * 2).coerceAtLeast(0.dp)
    return ((inner + PosterGap) / (posterMin + PosterGap)).toInt().coerceAtLeast(1)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DiscoveryContent(
    recent: List<String>,
    latest: List<Card>?,
    columns: Int,
    onRecent: (String) -> Unit,
    onClear: () -> Unit,
    onOpen: (Card) -> Unit,
    onMenu: (Card) -> Unit,
) {
    val look = look
    val clearLabel = stringResource(R.string.search_clear_recent)
    LazyColumn(
        Modifier.fillMaxSize(),
        contentPadding = PaddingValues(top = 8.dp, bottom = pageEnd()),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (recent.isNotEmpty()) {
            item(key = "recent") {
                Column(Modifier.fillMaxWidth().padding(horizontal = Side)) {
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            stringResource(R.string.search_recent).uppercase(),
                            Modifier.weight(1f).semantics { heading() },
                            color = look.inkMuted,
                            style = Type.xs,
                            fontWeight = FontWeight.SemiBold,
                        )
                        Box(
                            Modifier
                                .minimumInteractiveComponentSize()
                                .focusRing(Shapes.control)
                                .clip(Shapes.control)
                                .clickable(role = Role.Button, onClick = onClear)
                                .semantics { contentDescription = clearLabel }
                                .padding(horizontal = 4.dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                stringResource(R.string.library_clear),
                                color = look.brand,
                                style = Type.sm,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        for (term in recent) {
                            Pill(term, false, { onRecent(term) })
                        }
                    }
                }
            }
        }
        if (latest != null && latest.isNotEmpty()) {
            item(key = "latest-title") { Heading(stringResource(R.string.search_recently_added)) }
            items(latest.chunked(columns), key = { row -> "latest:" + row.first().id }) { row ->
                PosterRow(row, columns, onOpen, onMenu)
            }
        }
    }
}

@Composable
private fun ResultsContent(
    found: SearchResults,
    columns: Int,
    shown: SearchKind,
    onChoose: (SearchKind) -> Unit,
    onOpen: (Card) -> Unit,
    onMenu: (Card) -> Unit,
    onPerson: (SearchPerson) -> Unit,
) {
    val groups = found.shelves.filter { shown == SearchKind.ALL || it.kind == shown }
    LazyColumn(
        Modifier.fillMaxSize(),
        contentPadding = PaddingValues(top = 8.dp, bottom = pageEnd()),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item(key = "kinds") { KindRow(found.kinds, shown, onChoose) }
        for (group in groups) {
            item(key = "title:" + group.kind.name) { Heading(group.title) }
            when (group.kind) {
                SearchKind.PEOPLE -> item(key = "people:" + group.kind.name) {
                    LazyRow(
                        Modifier.fillMaxWidth(),
                        contentPadding = PaddingValues(horizontal = Side),
                    ) {
                        items(group.people, key = { it.id }) { person ->
                            PersonCard(
                                person.name,
                                person.picture,
                                person.initials,
                                person.avatar.toInt(),
                                onClick = { onPerson(person) },
                            )
                        }
                    }
                }
                SearchKind.EPISODES -> item(key = "episodes:" + group.kind.name) {
                    LazyRow(
                        Modifier.fillMaxWidth(),
                        contentPadding = PaddingValues(horizontal = Side),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        items(group.cards, key = { it.id }) { card ->
                            ItemCard(
                                card,
                                onClick = { onOpen(card) },
                                modifier = Modifier.width(cardWidth(true)),
                                landscape = true,
                                onMenu = { onMenu(card) },
                            )
                        }
                    }
                }
                else -> items(group.cards.chunked(columns), key = { row -> "titles:" + row.first().id }) { row ->
                    PosterRow(row, columns, onOpen, onMenu)
                }
            }
        }
    }
}

@Composable
private fun KindRow(kinds: List<SearchKindCount>, chosen: SearchKind, onChoose: (SearchKind) -> Unit) {
    LazyRow(
        Modifier.fillMaxWidth(),
        contentPadding = PaddingValues(horizontal = Side),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items(kinds, key = { it.kind.name }) { info ->
            Pill(
                info.label + " " + info.count,
                chosen = info.kind == chosen,
                onClick = { onChoose(info.kind) },
                enabled = info.count > 0u,
            )
        }
    }
}

@Composable
private fun PosterRow(cards: List<Card>, columns: Int, onOpen: (Card) -> Unit, onMenu: (Card) -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = Side),
        horizontalArrangement = Arrangement.spacedBy(PosterGap),
    ) {
        for (card in cards) {
            ItemCard(
                card,
                onClick = { onOpen(card) },
                modifier = Modifier.weight(1f),
                onMenu = { onMenu(card) },
            )
        }
        repeat(columns - cards.size) { Spacer(Modifier.weight(1f)) }
    }
}
