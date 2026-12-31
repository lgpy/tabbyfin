package io.github.lgpy.tabbyfin.pages.menus

import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.PlayerCommand
import io.github.lgpy.tabbyfin.bridge.PlayerMenuData
import io.github.lgpy.tabbyfin.bridge.PlayerState
import io.github.lgpy.tabbyfin.ui.Hairline
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.SwitchRow

/** How the picture fills the screen, and deinterlacing when libmpv plays. */
@Composable
fun ShapeMenu(
    state: PlayerState,
    data: PlayerMenuData?,
    problem: String?,
    onRetry: () -> Unit,
    onClose: () -> Unit,
) {
    val signed = LocalSigned.current
    MenuSheet(stringResource(R.string.player_aspect), onClose, data, problem, onRetry) { info ->
        items(info.shapes, key = { "shape-${it.shape.name}" }) { choice ->
            val chosen = choice.shape == state.shape
            ListRow(
                choice.label,
                if (chosen) {
                    null
                } else {
                    {
                        signed.live.player(PlayerCommand.SetShape(choice.shape))
                        onClose()
                    }
                },
                chosen = chosen,
            )
        }
        val deinterlace = info.deinterlace
        if (deinterlace != null) {
            item(key = "shape-divider") { Hairline(Modifier.padding(vertical = 8.dp)) }
            item(key = "shape-deinterlace") {
                SwitchRow(
                    stringResource(R.string.player_deinterlace),
                    deinterlace,
                    { on -> signed.live.playerSetDeinterlace(on) },
                )
            }
        }
    }
}
