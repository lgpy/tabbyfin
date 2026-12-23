package io.github.lgpy.tabbyfin.pages.menus

import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.PlayerMenuData
import io.github.lgpy.tabbyfin.bridge.PlayerState
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.SheetMessage

/** The playback speeds; a SyncPlay group keeps its own. */
@Composable
fun SpeedMenu(
    state: PlayerState,
    data: PlayerMenuData?,
    problem: String?,
    onRetry: () -> Unit,
    onClose: () -> Unit,
) {
    val signed = LocalSigned.current
    MenuSheet(stringResource(R.string.player_speed), onClose, data, problem, onRetry) { info ->
        if (info.inGroup) {
            item(key = "speed-group") { SheetMessage(stringResource(R.string.player_normal_in_syncplay)) }
        } else {
            items(info.speeds, key = { "speed-${it.speed}" }) { choice ->
                ListRow(
                    choice.label,
                    if (choice.chosen) {
                        null
                    } else {
                        {
                            signed.live.playerSetSpeed(choice.speed)
                            onClose()
                        }
                    },
                    chosen = choice.chosen,
                )
            }
        }
    }
}
