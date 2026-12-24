package io.github.lgpy.tabbyfin.pages.settings

import android.content.Context
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Signed
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.SimklStatus
import io.github.lgpy.tabbyfin.bridge.WatchedInfo
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

class WatchedState {
    var info by mutableStateOf<WatchedInfo?>(null)
    var busy by mutableStateOf(false)

    /** Simkl's page to approve the connection on, and its code, while that's waited for. */
    var waiting by mutableStateOf<Pair<String, String>?>(null)
    var connecting: Job? = null

    suspend fun read(signed: Signed) {
        info = try {
            signed.live.watchedInfo()
        } catch (_: BridgeException) {
            null
        }
    }
}

@Composable
fun rememberWatchedState(signed: Signed, active: Boolean): WatchedState {
    val state = remember(signed) { WatchedState() }
    LaunchedEffect(signed, active) {
        if (active) state.read(signed)
    }
    return state
}

/** What *Pick for me* learns from: the titles deleted since, and the user's Simkl list. */
internal fun LazyListScope.picksItems(
    context: Context,
    query: String,
    signed: Signed,
    controllers: SettingsControllers,
) {
    val state = controllers.watched
    rowItem(SettingsSection.Picks, R.string.settings_watched, context, query) {
        val run = rememberRun(signed, state)
        val gone = state.info?.gone?.toInt()
        SettingRow(
            stringResource(R.string.settings_watched),
            words = stringResource(R.string.settings_watched_detail),
            note = gone?.let { stringResource(R.string.settings_watched_count, it.toString()) },
        ) {
            if (gone != null && gone > 0) {
                RowButton(
                    stringResource(R.string.settings_watched_forget),
                    { run { signed.live.forgetDeleted() } },
                    enabled = !state.busy,
                )
            }
        }
    }
    val simkl = state.info?.simkl
    if (simkl == null || simkl == SimklStatus.Unavailable) return
    rowItem(SettingsSection.Picks, R.string.settings_simkl, context, query) {
        val run = rememberRun(signed, state)
        val links = LocalUriHandler.current
        val waiting = state.waiting
        SettingRow(
            stringResource(R.string.settings_simkl),
            words = stringResource(R.string.settings_simkl_detail),
            note = when {
                waiting != null -> stringResource(R.string.settings_simkl_waiting, waiting.second)
                simkl is SimklStatus.On -> stringResource(R.string.settings_simkl_connected, simkl.titles.toString())
                else -> null
            },
        ) {
            when {
                waiting != null -> RowButton(stringResource(R.string.settings_simkl_cancel), { state.connecting?.cancel() })
                simkl is SimklStatus.On -> RowButton(
                    stringResource(R.string.settings_simkl_disconnect),
                    { run { signed.live.disconnectSimkl() } },
                    enabled = !state.busy,
                    busy = state.busy,
                )
                else -> RowButton(
                    stringResource(R.string.settings_simkl_connect),
                    {
                        run {
                            val code = signed.live.connectSimkl()
                            try {
                                state.waiting = code.url() to code.code()
                                runCatching { links.openUri(code.url()) }
                                signed.live.finishSimkl(code)
                            } finally {
                                state.waiting = null
                                code.destroy()
                            }
                        }
                    },
                    enabled = !state.busy,
                    busy = state.busy,
                )
            }
        }
        if (waiting != null) {
            LinkText(stringResource(R.string.settings_simkl_open)) { runCatching { links.openUri(waiting.first) } }
        } else if (simkl is SimklStatus.On) {
            LinkText(stringResource(R.string.settings_simkl_site)) { runCatching { links.openUri("https://simkl.com") } }
        }
    }
}

/** Runs one change at a time, says what went wrong and reads how things stand after it. */
@Composable
private fun rememberRun(signed: Signed, state: WatchedState): (suspend () -> Unit) -> Unit {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    return { work ->
        state.connecting = scope.launch {
            state.busy = true
            try {
                work()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (problem: BridgeException) {
                signed.say(problem.words(context))
            } finally {
                state.busy = false
            }
            state.read(signed)
        }
    }
}