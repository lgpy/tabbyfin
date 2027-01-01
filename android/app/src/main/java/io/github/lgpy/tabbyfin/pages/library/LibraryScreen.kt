package io.github.lgpy.tabbyfin.pages.library

import io.github.lgpy.tabbyfin.ui.tv
import io.github.lgpy.tabbyfin.rememberHideBars
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.load
import io.github.lgpy.tabbyfin.pageEnd
import io.github.lgpy.tabbyfin.pages.ItemMenu
import io.github.lgpy.tabbyfin.topRoom
import io.github.lgpy.tabbyfin.ui.Empty
import io.github.lgpy.tabbyfin.ui.Failed
import io.github.lgpy.tabbyfin.ui.Gap
import io.github.lgpy.tabbyfin.ui.GridItemCard
import io.github.lgpy.tabbyfin.ui.GridPlaceholder
import io.github.lgpy.tabbyfin.ui.Loading
import io.github.lgpy.tabbyfin.ui.Pulls
import io.github.lgpy.tabbyfin.ui.pullable
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.ui.posterMin
import io.github.lgpy.tabbyfin.ui.wide
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

/** A library's or folder's grid, toolbar, sheets and alphabet jump bar. */
@Composable
internal fun LibraryScreen(id: String, name: String) {
    val signed = LocalSigned.current
    val context = LocalContext.current
    var setup by remember(id) { mutableStateOf<io.github.lgpy.tabbyfin.bridge.LibrarySetup?>(null) }
    var problem by remember(id) { mutableStateOf<String?>(null) }
    var attempts by remember(id) { mutableIntStateOf(0) }
    LaunchedEffect(signed, id, attempts) {
        try {
            setup = signed.live.librarySetup(id)
            problem = null
        } catch (cancel: CancellationException) {
            throw cancel
        } catch (failure: BridgeException) {
            problem = failure.words(context)
        }
    }
    val loaded = setup
    when {
        loaded != null -> LibraryContent(id, name, loaded)
        problem != null -> Box(Modifier.fillMaxSize().padding(top = topRoom())) {
            Failed(problem!!, { attempts++ })
        }
        else -> Loading()
    }
}

@Composable
private fun LibraryContent(id: String, name: String, setup: io.github.lgpy.tabbyfin.bridge.LibrarySetup) {
    val signed = LocalSigned.current
    val context = LocalContext.current
    val navigator = LocalNavigator.current
    val look = look
    val filtersLoad = load("library-filters-$id", live = false) { libraryFilters(id) }
    val filters = filtersLoad.value ?: setup.filters
    var view by remember(id) { mutableStateOf(setup.view) }
    var sheet by remember { mutableStateOf<LibrarySheet?>(null) }
    var menu by remember { mutableStateOf<io.github.lgpy.tabbyfin.bridge.Card?>(null) }
    val scope = rememberCoroutineScope()
    val grid = rememberLazyGridState()
    val pager = remember(id, setup.pageSize) { LibraryPager(id, setup.pageSize.toInt(), signed.live, context, scope) }
    val jumpJob = remember { arrayOfNulls<Job>(1) }
    val hideBars = rememberHideBars()
    val onChange: (io.github.lgpy.tabbyfin.bridge.LibraryChange) -> Unit = { change ->
        val next = signed.live.libraryChange(id, change)
        view = next
        scope.launch { grid.scrollToItem(0) }
        pager.restart()
    }
    LaunchedEffect(pager) { pager.restart() }
    val marks by signed.userData.collectAsStateWithLifecycle()
    var seenMarks by remember(id) { mutableIntStateOf(marks) }
    LaunchedEffect(marks) {
        if (marks != seenMarks) {
            seenMarks = marks
            pager.refresh()
        }
    }
    val version = pager.version
    LaunchedEffect(grid, pager, version) {
        snapshotFlow { visiblePages(grid, pager.pageSize) }
            .distinctUntilChanged()
            .collect { pager.show(it) }
    }
    val density = LocalDensity.current
    var rootTop by remember { mutableFloatStateOf(0f) }
    var headerBottom by remember { mutableFloatStateOf(0f) }
    Pulls(pager::refreshed) {
        BoxWithConstraints(Modifier.fillMaxSize().onGloballyPositioned { rootTop = it.positionInRoot().y }) {
            val width = maxWidth
            val total = pager.total
            val letters = pager.letters
            val problem = pager.problem
            // On a phone a library's own pill says its name.
            val title = name.takeIf { wide || tv || !navigator.atRoot }
            val top = topRoom()
            val bottom = pageEnd()
            val end = Side + if (letters) LETTERS_ROOM else 0.dp
            val roomy = if (wide) ((width - Side - end + Gap) / (posterMin + Gap)).toInt() else null
            // As many with the letter bar as without it: another sort leaves the posters their size.
            val columns = remember(width, roomy) {
                (roomy ?: signed.live.libraryGridColumns(width.value, true).toInt()).coerceAtLeast(1)
            }
            val headerVisible by remember(grid) {
                derivedStateOf { grid.layoutInfo.visibleItemsInfo.any { it.key == "toolbar" } }
            }
            val rowsTop = if (headerVisible) {
                val gap = with(density) { Gap.toPx() }
                with(density) { (headerBottom - rootTop + gap).coerceAtLeast(0f).toDp() }
            } else {
                0.dp
            }
            val firstTitle by remember(pager) { derivedStateOf { firstCardTitle(grid, pager) } }
            val currentLetter = remember(firstTitle) {
                firstTitle?.let { signed.live.libraryLetterOf(it).firstOrNull() }
            }
            if (total != null && total > 0) {
                LazyVerticalGrid(
                    state = grid,
                    columns = GridCells.Fixed(columns),
                    modifier = Modifier.fillMaxSize().padding(bottom = bottom),
                    contentPadding = PaddingValues(start = Side, end = end, top = top + 8.dp, bottom = 24.dp),
                    horizontalArrangement = androidx.compose.foundation.layout.Arrangement.spacedBy(Gap),
                    verticalArrangement = androidx.compose.foundation.layout.Arrangement.spacedBy(Gap),
                ) {
                    item(key = "toolbar", span = { GridItemSpan(maxLineSpan) }) {
                        LibraryToolbar(
                            title = title,
                            total = total,
                            view = view,
                            setup = setup,
                            onSort = { sheet = LibrarySheet.Sort },
                            onFilters = { sheet = LibrarySheet.Filters },
                            modifier = Modifier
                                .expandEnd(if (letters) LETTERS_ROOM else 0.dp)
                                .fillMaxWidth()
                                .onGloballyPositioned { headerBottom = it.boundsInRoot().bottom },
                        )
                    }
                    items(count = total, key = { it }) { index ->
                        val card = pager.card(index)
                        if (card != null) {
                            GridItemCard(
                                card,
                                onClick = { navigator.open(card) },
                                modifier = Modifier.fillMaxWidth(),
                                onMenu = { menu = card },
                            )
                        } else {
                            GridPlaceholder(Modifier.fillMaxWidth())
                        }
                    }
                }
                if (letters) {
                    JumpBar(
                        current = currentLetter,
                        onJump = { letter ->
                            jumpJob[0]?.cancel()
                            val count = total
                            if (count != null && count > 0) {
                                val amount = count
                                jumpJob[0] = scope.launch {
                                    try {
                                        val index = signed.live.libraryJump(id, letter.toString(), amount.toUInt())
                                        grid.scrollToItem(index.toInt() + 1)
                                        hideBars(index > 0u)
                                    } catch (cancel: CancellationException) {
                                        throw cancel
                                    } catch (failure: BridgeException) {
                                        signed.say(failure.words(context))
                                    }
                                }
                            }
                        },
                        modifier = Modifier
                            .align(Alignment.TopEnd)
                            .fillMaxHeight()
                            .padding(top = rowsTop, bottom = bottom)
                            .width(JUMP_TOUCH_WIDTH),
                    )
                }
                if (navigator.atRoot) {
                    Box(
                        Modifier
                            .align(Alignment.BottomCenter)
                            .fillMaxWidth()
                            .padding(bottom = bottom)
                            .height(32.dp)
                            .background(
                                Brush.verticalGradient(
                                    listOf(look.backdropBottom.copy(alpha = 0f), look.backdropBottom),
                                ),
                            ),
                    )
                }
            } else {
                Column(
                    Modifier.fillMaxSize().padding(start = Side, end = Side, top = top + 8.dp, bottom = bottom),
                ) {
                    LibraryToolbar(
                        title = title,
                        total = total,
                        view = view,
                        setup = setup,
                        onSort = { sheet = LibrarySheet.Sort },
                        onFilters = { sheet = LibrarySheet.Filters },
                    )
                    Spacer(Modifier.height(24.dp))
                    Box(Modifier.fillMaxWidth().weight(1f)) {
                        when {
                            problem != null -> Failed(problem, { pager.retry() })
                            total == 0 -> Empty(
                                stringResource(
                                    if (view.filtered) R.string.library_nothing_matches else R.string.library_nothing_yet,
                                ),
                                Modifier.pullable(),
                            )
                            else -> Loading()
                        }
                    }
                }
            }
            when (val open = sheet) {
                LibrarySheet.Sort -> LibrarySortSheet(setup, view, onChange) { sheet = null }
                LibrarySheet.Filters -> LibraryFiltersSheet(
                    setup,
                    filters,
                    view,
                    onChange,
                    onOpen = { row ->
                        sheet = if (row == FilterRow.Values) LibrarySheet.Values else LibrarySheet.Choices(row)
                    },
                    onClose = { sheet = null },
                )
                is LibrarySheet.Choices -> LibraryChoicesSheet(open.row, setup, filters, view, onChange) { sheet = null }
                LibrarySheet.Values -> LibraryValueFiltersSheet(id, filters, view, onChange) { sheet = null }
                null -> Unit
            }
        }
    }
    menu?.let { card -> ItemMenu(card) { menu = null } }
}

/** The pages the grid's visible cards are on. */
private fun visiblePages(grid: LazyGridState, pageSize: Int): Set<Int> =
    grid.layoutInfo.visibleItemsInfo.mapNotNull { info -> (info.key as? Int)?.div(pageSize) }.toSet()

/** The first row in view: the first card at least half on screen; its title names the letter. */
private fun firstCardTitle(grid: LazyGridState, pager: LibraryPager): String? {
    val first = grid.layoutInfo.visibleItemsInfo
        .filter { it.key is Int && it.offset.y + it.size.height / 2 >= 0 }
        .minByOrNull { it.index } ?: return null
    val index = first.key as? Int ?: return null
    return pager.card(index)?.title
}

/** Lets the grid's header span the letter bar's margin as well, so its controls stay inset alike. */
private fun Modifier.expandEnd(extra: Dp): Modifier {
    if (extra.value <= 0f) return this
    return layout { measurable, constraints ->
        val width = constraints.maxWidth
        val grown = if (width == Constraints.Infinity) width else width + extra.roundToPx()
        val placeable = measurable.measure(constraints.copy(minWidth = grown, maxWidth = grown))
        layout(width, placeable.height) { placeable.place(0, 0) }
    }
}
