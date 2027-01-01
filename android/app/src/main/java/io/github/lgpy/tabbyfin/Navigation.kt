package io.github.lgpy.tabbyfin

import kotlinx.coroutines.flow.first
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.DisposableEffect
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.runtime.SideEffect
import io.github.lgpy.tabbyfin.ui.Motion
import io.github.lgpy.tabbyfin.ui.hueOf
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.ui.tv
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.Modifier
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.CardKind
import io.github.lgpy.tabbyfin.bridge.LibraryInfo
import io.github.lgpy.tabbyfin.bridge.LiveSession
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.flow.StateFlow

/** A page. */
sealed interface Route {
    /** The dock's own pages. */
    sealed interface Tab : Route

    data object Home : Tab
    data class LibraryTab(val library: LibraryInfo) : Tab
    data object Favorites : Tab

    /** A film, a show, a season, an episode, a collection or a playlist. */
    data class Item(val id: String) : Route

    /** A folder inside a library. */
    data class Folder(val id: String, val name: String) : Route
    data class Person(val id: String) : Route
    data object Search : Route
    data object Downloads : Route

    /** [section] is the settings page to open, or `null` for the list of them. */
    data class Settings(val section: String? = null) : Route
}

/** A page that's open: what it loaded is kept while it's in the stack, so Back shows it at once. */
class Entry(val route: Route) {
    val key = ids.incrementAndGet()
    internal val loads = mutableStateMapOf<Any, Loads<*>>()

    /** What the remote was last on here, and that it's to go back there. */
    internal var focused: String? = null
    internal var returns = false

    /** The top row and the dock have slid away: the page was scrolled down. */
    internal var away by mutableStateOf(false)

    /** The hue the page takes from its poster, and how far its colours have come in. */
    internal var hue by mutableStateOf<Float?>(null)
    internal val tint = Animatable(0f)

    /** What the More button in the page's corner opens, if it has one. */
    internal var more by mutableStateOf<(() -> Unit)?>(null)

    /** Asks the server for the page again, if it's one that can. */
    internal var refresh by mutableStateOf<(() -> Unit)?>(null)

    private companion object {
        val ids = AtomicInteger()
    }
}

/** A phone's three places. */
enum class Place { Home, Library, Search }

/** The open pages: a tab, and those opened from it. [offline] there are no tabs, only Downloads. */
@Stable
class Navigator(val offline: Boolean = false) {
    private val stack = mutableStateListOf(Entry(if (offline) Route.Downloads else Route.Home))
    val current: Entry get() = stack.last()
    val tab: Route.Tab? get() = stack.first().route as? Route.Tab

    /** Which of a phone's places the open pages are in. */
    val place: Place get() = when (stack.first().route) {
        Route.Home -> Place.Home
        Route.Search -> Place.Search
        else -> Place.Library
    }

    /** What the library was last on: a library, the favorites or the downloads. */
    var shelf by mutableStateOf<Route?>(null)
        private set

    /** Whether the page is the one the others were opened from, with no Back. */
    val atRoot: Boolean get() = stack.size == 1

    /** Whether the page has a dock. */
    val docked: Boolean get() = atRoot

    /** Whether Back has a page to go to. From the first one it's the system's: it leaves the app. */
    val goesBack: Boolean get() = !atRoot || (!offline && tab != Route.Home)

    /** The player's page is over the others. */
    var player by mutableStateOf(false)

    fun open(route: Route) {
        if (route is Route.Tab) return start(route)
        if (stack.last().route != route) stack += Entry(route)
    }

    /** Opens a page as the one the others are opened from. */
    fun start(route: Route) {
        stack.clear()
        stack += Entry(route)
        if (place == Place.Library) shelf = route
    }

    /** Opens what a card is of. */
    fun open(card: Card) = open(
        when (card.kind) {
            CardKind.PERSON -> Route.Person(card.id)
            CardKind.FOLDER -> Route.Folder(card.id, card.title)
            else -> Route.Item(card.id)
        },
    )

    /** Goes back a page: from a tab to Home, and from Home nowhere (`false`: the app closes). */
    fun back(): Boolean {
        when {
            stack.size > 1 -> {
                stack.removeAt(stack.lastIndex)
                current.returns = true
            }
            goesBack -> open(Route.Home)
            else -> return false
        }
        return true
    }
}

val LocalSigned = staticCompositionLocalOf<Signed> { error("nobody is signed in here") }
val LocalNavigator = staticCompositionLocalOf<Navigator> { error("no navigator here") }
private val LocalEntry = staticCompositionLocalOf<Entry> { error("not on a page") }

/** For a page that moves by itself, as the letter bar has it: slides the frame's bars away, or back. */
@Composable
fun rememberHideBars(): (Boolean) -> Unit {
    val entry = LocalEntry.current
    return remember(entry) { { away -> entry.away = away } }
}

/** Gives the page the colours of its poster. */
@Composable
fun PageColours(poster: String?) {
    val entry = LocalEntry.current
    val context = LocalContext.current
    val still = look.still
    LaunchedEffect(entry, poster) {
        if (poster == null || entry.hue != null) return@LaunchedEffect
        entry.hue = hueOf(context, poster) ?: return@LaunchedEffect
        if (still) entry.tint.snapTo(1f)
    }
    // Leaving before they're all in doesn't leave the page halfway.
    LaunchedEffect(entry.hue) { if (entry.hue != null) entry.tint.animateTo(1f, tween(if (still) 0 else Motion.CROSSFADE)) }
}

/** Puts a More button in the page's corner, across from Back. */
@Composable
fun PageMore(onMore: (() -> Unit)?) {
    val entry = LocalEntry.current
    SideEffect { entry.more = onMore }
}

/** Lets the page be asked for again from elsewhere than itself. */
@Composable
fun PageRefresh(refresh: () -> Unit) {
    val entry = LocalEntry.current
    DisposableEffect(entry, refresh) {
        entry.refresh = refresh
        onDispose { if (entry.refresh === refresh) entry.refresh = null }
    }
}

/** On a television, Back puts the remote on what a page was left from: each of those has a [key]. */
@Composable
fun Modifier.remembersFocus(key: String): Modifier {
    if (!tv) return this
    val entry = LocalEntry.current
    val requester = remember { FocusRequester() }
    LaunchedEffect(entry, key) {
        if (entry.returns && entry.focused == key) {
            entry.returns = false
            runCatching { requester.requestFocus() }
        }
    }
    return onFocusChanged { if (it.hasFocus && !entry.returns) entry.focused = key }.focusRequester(requester)
}

/** Draws the open page, with its scroll and fields as they were left. */
@Composable
fun Pages(navigator: Navigator, page: @Composable (Route) -> Unit) {
    val holder = rememberSaveableStateHolder()
    val entry = navigator.current
    holder.SaveableStateProvider(entry.key) {
        CompositionLocalProvider(LocalEntry provides entry) { page(entry.route) }
    }
}

/** Something a page asks the server for. */
@Stable
class Loads<T> {
    /** What came last; it stays while it's asked for again. */
    var value by mutableStateOf<T?>(null)
        internal set

    /** Why the last request failed, if it did. */
    var problem by mutableStateOf<String?>(null)
        internal set
    internal var asked by mutableIntStateOf(0)
    internal var answered: Any? = null

    /** The last of [asked] that was answered, well or not. */
    internal var settled by mutableIntStateOf(0)

    /** Counts the answers up: what a page loads beside this is asked for again with it. */
    var answers by mutableIntStateOf(0)
        internal set

    fun retry() {
        problem = null
        asked++
    }

    /** [retry], waiting for the answer: gives back what went wrong. */
    suspend fun refresh(): String? {
        retry()
        val mine = asked
        snapshotFlow { settled }.first { it >= mine }
        return problem
    }
}

/**
 * Loads something for this page, by [key]. It's kept with the page, and asked for again when the
 * user's marks change or they come back to the app ([live] = false leaves it), or on [Loads.retry].
 */
@Composable
fun <T> load(key: Any, live: Boolean = true, request: suspend LiveSession.() -> T): Loads<T> {
    val signed = LocalSigned.current
    val context = LocalContext.current
    @Suppress("UNCHECKED_CAST")
    val loads = LocalEntry.current.loads.getOrPut(key) { Loads<T>() } as Loads<T>
    val marks by signed.userData.collectAsStateWithLifecycle()
    val wanted = loads.asked to if (live) marks else 0
    LaunchedEffect(loads, wanted) {
        if (loads.answered == wanted) return@LaunchedEffect
        try {
            loads.value = signed.live.request()
            loads.problem = null
            loads.answered = wanted
            loads.answers++
        } catch (problem: BridgeException) {
            loads.problem = problem.words(context)
        }
        loads.settled = wanted.first
    }
    return loads
}

/**
 * What the engine says of something it keeps, asked for again whenever [changes] counts up:
 * `watch(signed.downloads) { downloads() }`. `null` until it first answers.
 */
@Composable
fun <T> watch(changes: StateFlow<Int>, see: suspend LiveSession.() -> T): T? {
    val signed = LocalSigned.current
    var seen by remember(signed) { mutableStateOf<T?>(null) }
    val count by changes.collectAsStateWithLifecycle()
    LaunchedEffect(signed, count) {
        // The session has ended: what was last seen stays.
        seen = try { signed.live.see() } catch (_: BridgeException) { seen }
    }
    return seen
}
