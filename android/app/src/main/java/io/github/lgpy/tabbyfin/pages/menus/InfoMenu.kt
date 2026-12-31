package io.github.lgpy.tabbyfin.pages.menus

import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.InfoRow
import io.github.lgpy.tabbyfin.bridge.PlayerState
import io.github.lgpy.tabbyfin.ui.PlayerSheet
import io.github.lgpy.tabbyfin.ui.SheetFailed
import io.github.lgpy.tabbyfin.ui.SheetLoading
import io.github.lgpy.tabbyfin.ui.SheetMessage
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.delay

/** How often the open info sheet asks the player for its numbers. */
private const val POLL_MS = 1_000L

/** The playback statistics, asked for again every second while the sheet is open. */
@Composable
fun InfoMenu(state: PlayerState, onClose: () -> Unit) {
    val signed = LocalSigned.current
    val context = LocalContext.current
    var rows by remember(state.item.id) { mutableStateOf<List<InfoRow>?>(null) }
    var problem by remember(state.item.id) { mutableStateOf<String?>(null) }
    var attempt by remember(state.item.id) { mutableIntStateOf(0) }
    LaunchedEffect(signed, state.item.id, attempt) {
        while (true) {
            try {
                rows = signed.live.playerInfo()
                problem = null
            } catch (error: BridgeException) {
                if (rows == null) {
                    problem = error.words(context)
                    break
                }
            }
            delay(POLL_MS)
        }
    }
    PlayerSheet(stringResource(R.string.player_info_title), onClose) {
        val shown = rows
        val failed = problem
        if (shown == null) {
            if (failed != null) {
                item(key = "info-problem") { SheetFailed(failed, { attempt++ }) }
            } else {
                item(key = "info-loading") { SheetLoading() }
            }
        } else if (shown.isEmpty()) {
            item(key = "info-empty") { SheetMessage(stringResource(R.string.media_info_none)) }
        } else {
            itemsIndexed(shown, key = { index, _ -> "info-$index" }) { _, row -> MenuInfoRow(row) }
        }
    }
}
