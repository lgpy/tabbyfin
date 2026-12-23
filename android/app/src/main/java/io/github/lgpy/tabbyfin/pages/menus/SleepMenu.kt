package io.github.lgpy.tabbyfin.pages.menus

import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.PlayerCommand
import io.github.lgpy.tabbyfin.bridge.PlayerMenuData
import io.github.lgpy.tabbyfin.bridge.PlayerState
import io.github.lgpy.tabbyfin.bridge.Sleep
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.SheetMessage

/** The sleep timer: off, a number of minutes, or held to the end of the item. */
@Composable
fun SleepMenu(
    state: PlayerState,
    data: PlayerMenuData?,
    problem: String?,
    onRetry: () -> Unit,
    minutes: Long,
    onMinutes: (Long) -> Unit,
    onClose: () -> Unit,
) {
    val signed = LocalSigned.current
    MenuSheet(stringResource(R.string.player_sleep), onClose, data, problem, onRetry) { info ->
        if (!info.sleepOffered) {
            item(key = "sleep-unavailable") { SheetMessage(stringResource(R.string.player_sleep_unavailable)) }
        } else {
            val off = state.sleepLeftMs == null && !state.sleepAtEnd
            item(key = "sleep-status") { MenuNote(info.sleepText) }
            item(key = "sleep-off") {
                ListRow(
                    stringResource(R.string.player_sleep_off),
                    if (off) {
                        null
                    } else {
                        {
                            signed.live.player(PlayerCommand.SetSleep(null))
                            onClose()
                        }
                    },
                    chosen = off,
                )
            }
            items(info.sleepMinutes, key = { "sleep-$it" }) { choice ->
                val chosen = !state.sleepAtEnd && state.sleepLeftMs != null && minutes == choice.toLong()
                ListRow(
                    stringResource(R.string.player_sleep_left, choice.toString()),
                    if (chosen) {
                        null
                    } else {
                        {
                            onMinutes(choice.toLong())
                            signed.live.player(PlayerCommand.SetSleep(Sleep.Minutes(choice)))
                            onClose()
                        }
                    },
                    chosen = chosen,
                )
            }
            item(key = "sleep-end") {
                ListRow(
                    stringResource(R.string.player_sleep_end),
                    if (state.sleepAtEnd) {
                        null
                    } else {
                        {
                            signed.live.player(PlayerCommand.SetSleep(Sleep.EndOfItem))
                            onClose()
                        }
                    },
                    chosen = state.sleepAtEnd,
                )
            }
        }
    }
}
