package io.github.lgpy.tabbyfin.pages.menus

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.PlayerMenuData
import io.github.lgpy.tabbyfin.bridge.PlayerState
import io.github.lgpy.tabbyfin.pages.PlayerMenu
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.ListRow

/** The player's other menus, each a row that leads to its sheet. */
@Composable
fun MoreMenu(
    state: PlayerState,
    data: PlayerMenuData?,
    problem: String?,
    onRetry: () -> Unit,
    onPick: (PlayerMenu) -> Unit,
    onClose: () -> Unit,
) {
    MenuSheet(stringResource(R.string.item_more), onClose, data, problem, onRetry) { info ->
        val audioValue = state.audioTracks.firstOrNull { it.index == info.audioShown }?.label
        val subtitleValue = state.subtitleTracks.firstOrNull { it.index == info.subtitleShown }?.label
        val qualityValue = state.sources.firstOrNull { it.index == state.source }?.label
        val speedValue = info.speeds.firstOrNull { it.chosen }?.label
        val shapeValue = info.shapes.firstOrNull { it.chosen }?.label
        item(key = "more-audio") {
            ListRow(
                stringResource(R.string.player_audio),
                { onPick(PlayerMenu.Audio) },
                icon = Icons.Audiotrack,
                value = audioValue,
                leads = true,
            )
        }
        item(key = "more-subtitles") {
            ListRow(
                stringResource(R.string.player_subtitles),
                { onPick(PlayerMenu.Subtitles) },
                icon = Icons.ClosedCaption,
                value = subtitleValue,
                enabled = state.subtitleTracks.isNotEmpty() || info.canSearchSubtitles,
                leads = true,
            )
        }
        item(key = "more-quality") {
            ListRow(
                stringResource(R.string.player_quality),
                { onPick(PlayerMenu.Quality) },
                icon = Icons.HighQuality,
                value = qualityValue,
                leads = true,
            )
        }
        item(key = "more-speed") {
            ListRow(
                stringResource(R.string.player_speed),
                { onPick(PlayerMenu.Speed) },
                icon = Icons.Speed,
                value = speedValue,
                leads = true,
            )
        }
        item(key = "more-shape") {
            ListRow(
                stringResource(R.string.player_aspect),
                { onPick(PlayerMenu.Shape) },
                icon = Icons.AspectRatio,
                value = shapeValue,
                leads = true,
            )
        }
        item(key = "more-chapters") {
            ListRow(
                stringResource(R.string.player_chapters),
                { onPick(PlayerMenu.Chapters) },
                icon = Icons.ViewList,
                enabled = info.chapters.size >= 2,
                leads = true,
            )
        }
        item(key = "more-queue") {
            ListRow(
                stringResource(R.string.shell_queue),
                { onPick(PlayerMenu.Queue) },
                icon = Icons.PlaylistPlay,
                enabled = !info.inGroup,
                leads = true,
            )
        }
        item(key = "more-sleep") {
            ListRow(
                stringResource(R.string.player_sleep),
                { onPick(PlayerMenu.Sleep) },
                icon = Icons.WatchLater,
                value = info.sleepText,
                enabled = info.sleepOffered,
                leads = true,
            )
        }
        item(key = "more-info") {
            ListRow(
                stringResource(R.string.player_info_title),
                { onPick(PlayerMenu.Info) },
                icon = Icons.Info,
                leads = true,
            )
        }
    }
}
