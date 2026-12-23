package io.github.lgpy.tabbyfin

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.EaseOutCubic
import androidx.compose.animation.core.tween
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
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
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look

/** The room the top row takes at a page's top, under the status bar. */
val TopRoom = 56.dp

/** The room the dock takes at a tab's end, over the gesture bar. */
val DockRoom = 76.dp

/** The room to keep at a page's top, when it isn't headed by a picture: the status bar's and the top row's. */
@Composable
fun topRoom(): Dp = WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + TopRoom

/** The room to keep at a page's end: the gesture bar's, and on a tab the dock's. */
@Composable
fun pageEnd(): Dp {
    val bar = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    return bar + if (LocalNavigator.current.docked) DockRoom else Side
}

/** The most tabs in the dock: more libraries go in a menu. */
private const val TABS = 5

/**
 * A phone's frame: the page edge to edge, under a floating top row and, on a tab, a dock. Both
 * slide away as the page scrolls down and come back as it scrolls up.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun Frame(navigator: Navigator, libraries: List<LibraryInfo>, onAccount: () -> Unit, page: @Composable () -> Unit) {
    val entry = navigator.current
    var away by remember(entry) { mutableStateOf(false) }
    val step = with(LocalDensity.current) { 4.dp.toPx() }
    val follows = remember(entry) {
        object : NestedScrollConnection {
            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                if (consumed.y < -step) away = true
                if (consumed.y > step || available.y > 0) away = false
                return Offset.Zero
            }
        }
    }
    Box(Modifier.fillMaxSize().background(look.backdrop).nestedScroll(follows)) {
        page()
        val slide = tween<IntOffset>(200, easing = EaseOutCubic)
        AnimatedVisibility(
            !away && entry.route !is Route.Settings,
            Modifier.align(Alignment.TopCenter),
            enter = slideInVertically(slide) { -it },
            exit = slideOutVertically(slide) { -it },
        ) { TopRow(navigator, onAccount) }
        if (!WindowInsets.isImeVisible) {
            val docked = !away && navigator.docked
            Column(Modifier.align(Alignment.BottomCenter), horizontalAlignment = Alignment.CenterHorizontally) {
                CastBar()
                if (!docked) Spacer(Modifier.windowInsetsBottomHeight(WindowInsets.navigationBars))
                AnimatedVisibility(
                    docked,
                    enter = slideInVertically(slide) { it },
                    exit = slideOutVertically(slide) { it },
                ) { Dock(navigator, libraries) }
            }
        }
    }
}

@Composable
private fun TopRow(navigator: Navigator, onAccount: () -> Unit) {
    Row(
        Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal)).height(TopRoom).padding(horizontal = 12.dp).fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (navigator.atRoot) {
            Mascot(Face.Cute, Modifier.padding(start = 4.dp), 32.dp)
        } else {
            RoundButton(Icons.ArrowBack, stringResource(R.string.shell_back), { navigator.back() })
        }
        Box(Modifier.weight(1f))
        if (navigator.current.route != Route.Search && !navigator.offline) {
            RoundButton(Icons.Search, stringResource(R.string.shell_search), { navigator.open(Route.Search) })
        }
        SyncPlayButton()
        CastButton()
        RoundButton(Icons.AccountCircle, stringResource(R.string.settings_section_account), onAccount)
    }
}

private data class TabChoice(val route: Route.Tab, val icon: ImageVector, val name: String)

@Composable
private fun Dock(navigator: Navigator, libraries: List<LibraryInfo>) {
    val look = look
    val home = TabChoice(Route.Home, Icons.Home, stringResource(R.string.home_title))
    val favorites = TabChoice(Route.Favorites, Icons.Favorite, stringResource(R.string.home_favorites))
    val tabs = libraries.map { TabChoice(Route.LibraryTab(it), if (it.filters) Icons.VideoLibrary else Icons.Folder, it.name) }
    val fits = if (tabs.size + 2 <= TABS) tabs.size else TABS - 3
    val folded = tabs.drop(fits)
    var more by remember { mutableStateOf(false) }
    val shape = CircleShape
    Row(
        Modifier
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal))
            .padding(start = 24.dp, end = 24.dp, bottom = 8.dp)
            .widthIn(max = 480.dp)
            .fillMaxWidth()
            .height(60.dp)
            .shadow(12.dp, shape)
            .background(look.surface, shape)
            .border(1.dp, look.surfaceBorder, shape)
            .padding(6.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        @Composable
        fun tab(tab: TabChoice, chosen: Boolean, onClick: () -> Unit) {
            val ink = if (chosen) look.brandForeground else look.inkMuted
            Row(
                Modifier
                    .then(if (chosen) Modifier else Modifier.weight(1f))
                    .height(48.dp)
                    .clip(shape)
                    .then(if (chosen) Modifier.background(look.brand) else Modifier)
                    .clickable(role = Role.Tab, onClick = onClick)
                    .semantics {
                        contentDescription = tab.name
                        selected = chosen
                    }
                    .padding(horizontal = if (chosen) 16.dp else 0.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(tab.icon, null, Modifier.size(24.dp), tint = ink)
                if (chosen) {
                    Text(
                        tab.name,
                        Modifier.widthIn(max = 120.dp),
                        color = ink,
                        style = Type.sm,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        for (choice in listOf(home) + tabs.take(fits)) {
            tab(choice, navigator.tab == choice.route) { navigator.open(choice.route) }
        }
        if (folded.isNotEmpty()) {
            val open = folded.find { it.route == navigator.tab }
            val name = stringResource(R.string.shell_more_tabs)
            tab(open ?: TabChoice(Route.Home, Icons.MoreHoriz, name), open != null) { more = true }
        }
        tab(favorites, navigator.tab == Route.Favorites) { navigator.open(Route.Favorites) }
    }
    if (more) {
        Sheet(null, { more = false }) {
            for (choice in folded) {
                ListRow(choice.name, { more = false; navigator.open(choice.route) }, icon = choice.icon, chosen = choice.route == navigator.tab)
            }
        }
    }
}
