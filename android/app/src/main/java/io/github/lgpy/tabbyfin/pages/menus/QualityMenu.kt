package io.github.lgpy.tabbyfin.pages.menus

import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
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
import io.github.lgpy.tabbyfin.ui.SectionLabel
import io.github.lgpy.tabbyfin.ui.SheetMessage

/** The item's versions, and how what plays now is streamed: bitrate, codecs and resolution. */
@Composable
fun QualityMenu(
    state: PlayerState,
    data: PlayerMenuData?,
    problem: String?,
    onRetry: () -> Unit,
    onClose: () -> Unit,
) {
    val signed = LocalSigned.current
    MenuSheet(stringResource(R.string.player_quality), onClose, data, problem, onRetry) { info ->
        if (state.sources.size >= 2) {
            item(key = "quality-versions-label") { SectionLabel(stringResource(R.string.player_version)) }
            items(state.sources, key = { "version-${it.index}" }) { source ->
                val chosen = source.index == state.source
                ListRow(
                    source.label,
                    if (chosen) {
                        null
                    } else {
                        {
                            signed.live.player(PlayerCommand.SetSource(source.index))
                            onClose()
                        }
                    },
                    chosen = chosen,
                )
            }
            item(key = "quality-versions-divider") { Hairline(Modifier.padding(vertical = 8.dp)) }
        }
        item(key = "quality-playing-label") { SectionLabel(stringResource(R.string.player_info_playing)) }
        if (info.quality.isEmpty()) {
            item(key = "quality-empty") { SheetMessage(stringResource(R.string.media_info_none)) }
        } else {
            itemsIndexed(info.quality, key = { index, _ -> "quality-$index" }) { _, row -> MenuInfoRow(row) }
        }
    }
}
