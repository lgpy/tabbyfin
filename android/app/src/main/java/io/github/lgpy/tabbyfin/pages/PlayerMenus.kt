package io.github.lgpy.tabbyfin.pages

import io.github.lgpy.tabbyfin.ui.LocalWatching
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.PlayerMenuData
import io.github.lgpy.tabbyfin.pages.menus.AudioMenu
import io.github.lgpy.tabbyfin.pages.menus.ChaptersMenu
import io.github.lgpy.tabbyfin.pages.menus.InfoMenu
import io.github.lgpy.tabbyfin.pages.menus.MoreMenu
import io.github.lgpy.tabbyfin.pages.menus.QualityMenu
import io.github.lgpy.tabbyfin.pages.menus.QueueMenu
import io.github.lgpy.tabbyfin.pages.menus.ShapeMenu
import io.github.lgpy.tabbyfin.pages.menus.SleepMenu
import io.github.lgpy.tabbyfin.pages.menus.SpeedMenu
import io.github.lgpy.tabbyfin.pages.menus.SubtitleSearchMenu
import io.github.lgpy.tabbyfin.pages.menus.SubtitleSyncMenu
import io.github.lgpy.tabbyfin.pages.menus.SubtitlesMenu
import io.github.lgpy.tabbyfin.ui.Look
import io.github.lgpy.tabbyfin.ui.Themed
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.delay

/** A menu of the player's. */
enum class PlayerMenu { More, Audio, Subtitles, Quality, Speed, Shape, Chapters, Queue, Sleep, Info }

private enum class SubMenu { Search, Sync }

/** How often the open menu asks the engine for the values that move while it's open. */
private const val REFRESH_MS = 500L

/** Shows [menu] over the player. A menu may lead to another by itself. */
@Composable
fun PlayerMenus(menu: PlayerMenu, onClose: () -> Unit) {
    val signed = LocalSigned.current
    val context = LocalContext.current
    val playing by signed.playing.collectAsStateWithLifecycle()
    val state = playing?.state
    if (state == null) {
        LaunchedEffect(Unit) { onClose() }
        return
    }
    var current by remember(menu) { mutableStateOf(menu) }
    var sub by remember(menu) { mutableStateOf<SubMenu?>(null) }
    var syncPreferred by remember(menu) { mutableStateOf<String?>(null) }
    var data by remember { mutableStateOf<PlayerMenuData?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    var lastItem by remember { mutableStateOf<String?>(null) }
    var sleepMinutes by remember { mutableLongStateOf(0L) }
    val defaultSleepMinutes = data?.sleepMinutes?.firstOrNull()?.toLong() ?: 0L
    LaunchedEffect(defaultSleepMinutes) {
        if (sleepMinutes == 0L && defaultSleepMinutes != 0L) sleepMinutes = defaultSleepMinutes
    }

    LaunchedEffect(state.item.id) {
        val previous = lastItem
        lastItem = state.item.id
        if (previous != null && previous != state.item.id) onClose()
    }
    LaunchedEffect(signed, current, sub, state.item.id, attempt) {
        if (sub != null || current == PlayerMenu.Info) return@LaunchedEffect
        while (true) {
            try {
                data = signed.live.playerMenus()
                problem = null
            } catch (error: BridgeException) {
                if (data == null) {
                    problem = error.words(context)
                    break
                }
            }
            delay(REFRESH_MS)
        }
    }
    CompositionLocalProvider(LocalWatching provides true) { Themed(Look.OverVideo) {
        when {
            sub == SubMenu.Search -> SubtitleSearchMenu(state.item, onClose)
            sub == SubMenu.Sync -> SubtitleSyncMenu(state.item, syncPreferred, onClose)
            current == PlayerMenu.Info -> InfoMenu(state, onClose)
            current == PlayerMenu.More -> MoreMenu(
                state,
                data,
                problem,
                { attempt++ },
                { current = it },
                onClose,
            )
            current == PlayerMenu.Audio -> AudioMenu(state, data, problem, { attempt++ }, onClose)
            current == PlayerMenu.Subtitles -> SubtitlesMenu(
                state,
                data,
                problem,
                { attempt++ },
                onSearch = { sub = SubMenu.Search },
                onSync = {
                    syncPreferred = data?.syncPreferred
                    sub = SubMenu.Sync
                },
                onClose = onClose,
            )
            current == PlayerMenu.Quality -> QualityMenu(state, data, problem, { attempt++ }, onClose)
            current == PlayerMenu.Speed -> SpeedMenu(state, data, problem, { attempt++ }, onClose)
            current == PlayerMenu.Shape -> ShapeMenu(state, data, problem, { attempt++ }, onClose)
            current == PlayerMenu.Chapters -> ChaptersMenu(state, data, problem, { attempt++ }, onClose)
            current == PlayerMenu.Queue -> QueueMenu(state, data, problem, { attempt++ }, onClose)
            current == PlayerMenu.Sleep -> SleepMenu(
                state,
                data,
                problem,
                { attempt++ },
                sleepMinutes,
                { sleepMinutes = it },
                onClose,
            )
        }
    } }
}
