package io.github.lgpy.tabbyfin

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.ui.Motion
import io.github.lgpy.tabbyfin.ui.movingWidth
import io.github.lgpy.tabbyfin.bridge.LibraryInfo
import io.github.lgpy.tabbyfin.ui.Face
import io.github.lgpy.tabbyfin.ui.Focus
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Mascot
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.ui.holdsFocus
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.ui.watches

/** The menu's strip of icons, which pages keep clear of, and how wide it opens. */
private val STRIP = 72.dp
private val OPEN = 270.dp

/**
 * A television's frame: the page, and a menu at its start. The menu is a strip of icons, and opens
 * over the page only while the remote is in it.
 */
@Composable
fun TvFrame(navigator: Navigator, libraries: List<LibraryInfo>, onAccount: () -> Unit, page: @Composable () -> Unit) {
    val menu = remember { Focus() }
    // Where the remote waits between leaving the menu and the page having something to be on.
    val between = remember { FocusRequester() }
    fun leave() {
        runCatching { between.requestFocus() }
    }
    BackHandler(menu.on) { leave() }
    Box(Modifier.fillMaxSize().background(look.backdrop)) {
        Box(Modifier.size(1.dp).focusRequester(between).focusable())
        Box(Modifier.fillMaxSize().padding(start = STRIP).holdsFocus(!menu.on && !navigator.player)) { page() }
        SideMenu(navigator, libraries, menu, onAccount) { leave() }
    }
}

@Composable
private fun SideMenu(
    navigator: Navigator,
    libraries: List<LibraryInfo>,
    menu: Focus,
    onAccount: () -> Unit,
    onLeave: () -> Unit,
) {
    val look = look
    val width = animateDpAsState(if (menu.on) OPEN else STRIP, tween(if (look.still) 0 else Motion.SLIDE, easing = Motion.EaseOut), label = "menu")
    val here = remember { FocusRequester() }
    val route = navigator.current.route
    val tabs = if (navigator.offline) emptyList() else tabsOf(libraries)
    // On a page opened from a tab the menu starts on that tab.
    val current: Route? = if (route is Route.Search || route is Route.Settings) route else navigator.tab
    val ground = look.backdropTop
    fun go(to: Route) {
        navigator.open(to)
        onLeave()
    }
    Column(
        Modifier
            .fillMaxHeight()
            .movingWidth(width)
            .background(
                if (menu.on) Brush.horizontalGradient(0f to ground, 0.86f to ground.copy(alpha = 0.98f), 1f to ground.copy(alpha = 0f))
                else Brush.horizontalGradient(listOf(ground.copy(alpha = 0f), ground.copy(alpha = 0f))),
            )
            .watches(menu)
            .focusProperties { onEnter = { runCatching { here.requestFocus() } } }
            .focusGroup()
            .padding(vertical = 27.dp),
    ) {
        Mascot(Face.Cute, Modifier.padding(start = 26.dp), 40.dp)
        Spacer(Modifier.height(20.dp))
        @Composable
        fun entry(icon: ImageVector, name: String, chosen: Boolean, onClick: () -> Unit) {
            Entry(icon, name, chosen, menu.on, if (chosen) Modifier.focusRequester(here) else Modifier, onClick)
        }
        Column(
            Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(vertical = 6.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (!navigator.offline) {
                entry(Icons.Search, stringResource(R.string.shell_search), current == Route.Search) { go(Route.Search) }
            }
            for (tab in tabs) entry(tab.icon, tab.name, current == tab.route) { go(tab.route) }
        }
        Column(Modifier.padding(top = 10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            entry(Icons.Settings, stringResource(R.string.shell_settings), current is Route.Settings) { go(Route.Settings()) }
            entry(Icons.AccountCircle, stringResource(R.string.settings_section_account), false, onAccount)
        }
    }
}

@Composable
private fun Entry(icon: ImageVector, name: String, chosen: Boolean, open: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val look = look
    val ink = if (chosen) look.brandForeground else look.ink
    Row(
        Modifier
            .padding(start = 26.dp, end = if (open) 44.dp else 6.dp)
            .then(if (open) Modifier.fillMaxWidth() else Modifier.width(40.dp))
            .focusRing(CircleShape)
            .clip(CircleShape)
            .then(if (chosen) Modifier.background(look.brand) else Modifier)
            .then(modifier)
            .clickable(role = Role.Tab, onClick = onClick)
            .semantics {
                contentDescription = name
                selected = chosen
            }
            .height(40.dp)
            .padding(horizontal = 9.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, null, Modifier.size(22.dp), tint = ink)
        if (open) Text(name, color = ink, style = Type.base, maxLines = 1, softWrap = false, overflow = TextOverflow.Ellipsis)
    }
}
