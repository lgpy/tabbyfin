package io.github.lgpy.tabbyfin

import io.github.lgpy.tabbyfin.ui.fadesAside
import io.github.lgpy.tabbyfin.ui.tinted
import io.github.lgpy.tabbyfin.ui.lerp
import io.github.lgpy.tabbyfin.ui.Wear
import io.github.lgpy.tabbyfin.ui.Avatar
import io.github.lgpy.tabbyfin.ui.Pill
import io.github.lgpy.tabbyfin.ui.assisted
import androidx.compose.material3.minimumInteractiveComponentSize
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsBottomHeight
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.ui.Motion
import io.github.lgpy.tabbyfin.ui.unlessStill
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.bridge.LibraryInfo
import io.github.lgpy.tabbyfin.pages.CastBar
import io.github.lgpy.tabbyfin.pages.CastButton
import io.github.lgpy.tabbyfin.pages.SyncPlayButton
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.Mascot
import io.github.lgpy.tabbyfin.ui.Face
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Sheet
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.ui.tv
import io.github.lgpy.tabbyfin.ui.wide

/** The room the top row takes at a page's top, under the status bar: a tablet's has the tabs in it. */
val TopRoom: Dp
    @Composable @ReadOnlyComposable get() = if (wide) 76.dp else 56.dp

/** The room the dock takes at a tab's end, over the gesture bar. */
val DockRoom = 76.dp

/** The room to keep at a page's top, when it isn't headed by a picture: the status bar's and the top row's. */
@Composable
fun topRoom(): Dp {
    if (tv) return 27.dp
    val bar = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    return bar + if (!wide && LocalNavigator.current.bare) 8.dp else TopRoom
}

/** A phone's Home and Search have nothing in the top row. */
private val Navigator.bare: Boolean get() = atRoot && !offline && place != Place.Library

/** The room to keep at a page's end: the gesture bar's, and on a tab the dock's. */
@Composable
fun pageEnd(): Dp {
    if (tv) return 27.dp
    val bar = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    return bar + if (LocalNavigator.current.docked && !wide) DockRoom else 16.dp
}

/**
 * The frame: the page edge to edge, under a floating top row. A phone has its three places in a dock,
 * and a tablet has the tabs in the top row, over every page. They slide away as the page scrolls down and come back as it scrolls up.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun Frame(navigator: Navigator, libraries: List<LibraryInfo>, onAccount: () -> Unit, page: @Composable () -> Unit) {
    if (tv) return TvFrame(navigator, libraries, onAccount, page)
    val entry = navigator.current
    val away = entry.away
    val step = with(LocalDensity.current) { 4.dp.toPx() }
    val follows = remember(entry) {
        object : NestedScrollConnection {
            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                if (consumed.y < -step) entry.away = true
                if (consumed.y > step || available.y > 0) entry.away = false
                return Offset.Zero
            }
        }
    }
    // A page in its poster's colours has the bars over it in them too.
    val base = look
    val worn = entry.hue?.let { hue -> lerp(base, remember(base, hue) { base.tinted(hue) }, entry.tint.value) } ?: base
    Wear(worn) { Box(Modifier.fillMaxSize().background(worn.backdrop).nestedScroll(follows)) {
        page()
        // The clock stays readable over what scrolls under it once the top row is away.
        AnimatedVisibility(away, Modifier.align(Alignment.TopCenter), enter = fadeIn(tween(Motion.SLIDE)).unlessStill(), exit = fadeOut(tween(Motion.SLIDE)).unlessStill()) {
            val top = look.backdropTop
            Box(
                Modifier
                    .fillMaxWidth()
                    .height(WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + 12.dp)
                    .background(Brush.verticalGradient(0.78f to top, 1f to top.copy(alpha = 0f))),
            )
        }
        val slide = tween<IntOffset>(Motion.SLIDE, easing = Motion.EaseOut)
        AnimatedVisibility(
            !away && (wide || entry.route !is Route.Settings),
            Modifier.align(Alignment.TopCenter),
            enter = slideInVertically(slide) { -it }.unlessStill(),
            exit = slideOutVertically(slide) { -it }.unlessStill(),
        ) { if (wide) WideRow(navigator, libraries, onAccount) else if (!navigator.bare) TopRow(navigator, libraries) }
        if (!WindowInsets.isImeVisible) {
            val docked = !away && navigator.docked && !wide
            Column(Modifier.align(Alignment.BottomCenter), horizontalAlignment = Alignment.CenterHorizontally) {
                CastBar()
                if (!docked) Spacer(Modifier.windowInsetsBottomHeight(WindowInsets.navigationBars))
                AnimatedVisibility(
                    docked,
                    enter = slideInVertically(slide) { it }.unlessStill(),
                    exit = slideOutVertically(slide) { it }.unlessStill(),
                ) { Dock(navigator, libraries, onAccount) }
            }
        }
    } }
}

/** A phone's top row: Back and the page's More, or what the library holds. */
@Composable
private fun TopRow(navigator: Navigator, libraries: List<LibraryInfo>) {
    Row(
        Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal)).height(TopRoom).padding(horizontal = 12.dp).fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (!navigator.atRoot) {
            RoundButton(Icons.ArrowBack, stringResource(R.string.shell_back), { navigator.back() })
            Box(Modifier.weight(1f))
            if (assisted()) navigator.current.refresh?.let { RoundButton(Icons.Refresh, stringResource(R.string.shell_refresh), it) }
            navigator.current.more?.let { RoundButton(Icons.MoreHoriz, stringResource(R.string.item_more), it) }
            return@Row
        }
        if (navigator.offline) {
            Text(
                stringResource(R.string.shell_offline_downloads),
                Modifier.weight(1f),
                color = look.inkMuted,
                style = Type.sm,
                textAlign = TextAlign.Center,
            )
        } else {
            Shelves(navigator, libraries, Modifier.weight(1f))
        }
    }
}

/** The account, as its avatar at the end of the dock; marked while watching with others. */
@Composable
private fun AccountButton(onAccount: () -> Unit) {
    val label = stringResource(R.string.settings_section_account)
    val signed = LocalSigned.current
    val grouped = watch(signed.together) { together() }?.syncplay?.inGroup == true
    val look = look
    Box(
        Modifier
            .size(48.dp)
            .focusRing(CircleShape)
            .clip(CircleShape)
            .clickable(role = Role.Button, onClick = onAccount)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Avatar(signed.info.username, size = 38.dp)
        if (grouped) {
            Icon(
                Icons.Groups,
                null,
                Modifier.align(Alignment.BottomEnd).size(20.dp).background(look.brand, CircleShape).padding(3.dp),
                tint = look.brandForeground,
            )
        }
    }
}

@Composable
private fun Actions(navigator: Navigator, onAccount: () -> Unit) {
    if (navigator.current.route != Route.Search && !navigator.offline) {
        RoundButton(Icons.Search, stringResource(R.string.shell_search), { navigator.open(Route.Search) })
    }
    SyncPlayButton()
    CastButton()
    RoundButton(Icons.AccountCircle, stringResource(R.string.settings_section_account), onAccount)
}

/** A tablet's top row: the tabs in the middle, in one pill with the open one filled. */
@Composable
private fun WideRow(navigator: Navigator, libraries: List<LibraryInfo>, onAccount: () -> Unit) {
    Box(
        Modifier
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
            .height(TopRoom)
            .padding(horizontal = 24.dp)
            .fillMaxWidth(),
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.align(Alignment.CenterStart)) {
            if (navigator.atRoot) {
                Mascot(Face.Cute, Modifier.padding(start = 8.dp), 36.dp)
            } else {
                RoundButton(Icons.ArrowBack, stringResource(R.string.shell_back), { navigator.back() })
            }
        }
        // The same room is left on both sides, so the pill is in the middle of the window.
        if (!navigator.offline) TabPill(navigator, libraries, Modifier.padding(horizontal = 216.dp))
        Row(
            Modifier.align(Alignment.CenterEnd),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) { Actions(navigator, onAccount) }
    }
}

/** The tabs by name. The libraries that don't fit are in a menu of their own. */
@Composable
private fun TabPill(navigator: Navigator, libraries: List<LibraryInfo>, modifier: Modifier = Modifier) {
    val look = look
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    val tabs = tabsOf(libraries)
    val home = tabs.first()
    val favorites = tabs.last()
    val shelves = tabs.subList(1, tabs.lastIndex)
    val moreName = stringResource(R.string.shell_more_tabs)
    var more by remember { mutableStateOf(false) }
    BoxWithConstraints(modifier) {
        fun room(name: String): Dp = with(density) { measurer.measure(name, Type.sm).size.width.toDp() } + 36.dp
        val fixed = room(home.name) + room(favorites.name) + 8.dp
        var fits = shelves.size
        if (fixed + shelves.fold(0.dp) { sum, tab -> sum + room(tab.name) } > maxWidth) {
            var left = maxWidth - fixed - room(moreName) - 24.dp
            fits = shelves.takeWhile { left -= room(it.name); left >= 0.dp }.size
        }
        val folded = shelves.drop(fits)
        Row(
            Modifier
                .height(48.dp)
                .clip(CircleShape)
                .background(look.surface.copy(alpha = 0.82f))
                .border(1.dp, look.surfaceBorder, CircleShape)
                .padding(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            @Composable
            fun tab(name: String, chosen: Boolean, onClick: () -> Unit) {
                Box(
                    Modifier
                        .fillMaxHeight()
                        .focusRing(CircleShape)
                        .clip(CircleShape)
                        .then(if (chosen) Modifier.background(look.brand) else Modifier)
                        .clickable(role = Role.Tab, onClick = onClick)
                        .semantics { selected = chosen }
                        .padding(horizontal = 16.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(name, color = if (chosen) look.brandForeground else look.ink, style = Type.sm, maxLines = 1)
                }
            }
            for (choice in listOf(home) + shelves.take(fits)) {
                tab(choice.name, navigator.current.route == choice.route) { navigator.open(choice.route) }
            }
            if (folded.isNotEmpty()) {
                val open = folded.find { it.route == navigator.current.route }
                tab(open?.name ?: moreName, open != null) { more = true }
            }
            tab(favorites.name, navigator.current.route == Route.Favorites) { navigator.open(Route.Favorites) }
        }
        if (more) FoldedTabs(navigator, folded) { more = false }
    }
}

@Composable
private fun FoldedTabs(navigator: Navigator, folded: List<TabChoice>, onClose: () -> Unit) {
    Sheet(null, onClose) {
        for (choice in folded) {
            ListRow(
                choice.name,
                { onClose(); navigator.open(choice.route) },
                icon = choice.icon,
                chosen = choice.route == navigator.tab,
            )
        }
    }
}

internal data class TabChoice(val route: Route.Tab, val icon: ImageVector, val name: String)

/** What a library holds, so that two of them can be told apart by it. */
private val LibraryInfo.icon: ImageVector
    get() = when {
        shows -> Icons.Tv
        filters -> Icons.Movie
        else -> Icons.Folder
    }

/** Home, the libraries in the user's order, then Favorites. */
@Composable
internal fun tabsOf(libraries: List<LibraryInfo>): List<TabChoice> = buildList {
    add(TabChoice(Route.Home, Icons.Home, stringResource(R.string.home_title)))
    for (library in libraries) {
        add(TabChoice(Route.LibraryTab(library), library.icon, library.name))
    }
    add(TabChoice(Route.Favorites, Icons.Favorite, stringResource(R.string.home_favorites)))
}

/** A phone's dock: Home, the library, Search and the account. Offline there are only the downloads. */
@Composable
private fun Dock(navigator: Navigator, libraries: List<LibraryInfo>, onAccount: () -> Unit) {
    val look = look
    val shape = CircleShape
    Row(
        Modifier
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal))
            .padding(bottom = 8.dp)
            .height(60.dp)
            .shadow(12.dp, shape)
            .background(look.surface, shape)
            .border(1.dp, look.surfaceBorder, shape)
            .padding(6.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        @Composable
        fun tab(place: Place, icon: ImageVector, name: String, onClick: () -> Unit) {
            val chosen = navigator.place == place
            val ink = if (chosen) look.brandForeground else look.inkMuted
            Row(
                Modifier
                    .height(48.dp)
                    .widthIn(min = 64.dp)
                    .focusRing(shape)
                    .clip(shape)
                    .then(if (chosen) Modifier.background(look.brand) else Modifier)
                    .clickable(role = Role.Tab, onClick = onClick)
                    .semantics {
                        contentDescription = name
                        selected = chosen
                    }
                    .padding(horizontal = if (chosen) 20.dp else 0.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(icon, null, Modifier.size(24.dp), tint = ink)
                if (chosen) {
                    Text(
                        name,
                        Modifier.widthIn(max = 104.dp),
                        color = ink,
                        style = Type.sm,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        if (navigator.offline) {
            tab(Place.Library, Icons.Download, stringResource(R.string.shell_downloads)) {}
            AccountButton(onAccount)
            return@Row
        }
        tab(Place.Home, Icons.Home, stringResource(R.string.home_title)) { navigator.start(Route.Home) }
        tab(Place.Library, Icons.VideoLibrary, stringResource(R.string.shell_library)) {
            navigator.start(navigator.shelf ?: libraries.firstOrNull()?.let(Route::LibraryTab) ?: Route.Favorites)
        }
        tab(Place.Search, Icons.Search, stringResource(R.string.shell_search)) { navigator.start(Route.Search) }
        AccountButton(onAccount)
    }
}

/** Where the row of shelves fades out at the edge; its last pill stops short of it. */
private val FADE = 24.dp

/** What the library holds, across a phone's top: each library, the favorites and the downloads. */
@Composable
private fun Shelves(navigator: Navigator, libraries: List<LibraryInfo>, modifier: Modifier) {
    val here = navigator.current.route
    val row = rememberScrollState()
    Row(
        modifier.fadesAside(FADE).horizontalScroll(row).padding(start = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val shelves = libraries.map { Route.LibraryTab(it) to it.name } +
            (Route.Favorites to stringResource(R.string.home_favorites)) +
            (Route.Downloads to stringResource(R.string.shell_downloads))
        for ((route, name) in shelves) {
            val chosen = route == here
            val into = remember { BringIntoViewRequester() }
            if (chosen) LaunchedEffect(Unit) { into.bringIntoView() }
            Pill(name, chosen, { if (!chosen) navigator.start(route) }, Modifier.bringIntoViewRequester(into).padding(end = if (route == Route.Downloads) FADE else 0.dp))
        }
    }
}
