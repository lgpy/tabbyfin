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
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.SectionLabel
import io.github.lgpy.tabbyfin.ui.SheetMessage
import io.github.lgpy.tabbyfin.ui.StepperRow

/** The subtitle tracks, their delay, size and position, another subtitle, and search and sync. */
@Composable
fun SubtitlesMenu(
    state: PlayerState,
    data: PlayerMenuData?,
    problem: String?,
    onRetry: () -> Unit,
    onSearch: () -> Unit,
    onSync: () -> Unit,
    onClose: () -> Unit,
) {
    val signed = LocalSigned.current
    MenuSheet(stringResource(R.string.player_subtitles), onClose, data, problem, onRetry) { info ->
        if (state.subtitleTracks.isEmpty()) {
            item(key = "subtitles-empty") { SheetMessage(stringResource(R.string.player_no_subtitles)) }
        } else {
            items(state.subtitleTracks, key = { "subtitle-${it.index}" }) { track ->
                ListRow(
                    track.label,
                    {
                        signed.live.player(PlayerCommand.SetSubtitle(track.index))
                        onClose()
                    },
                    line = track.detail,
                    chosen = track.index == info.subtitleShown,
                )
            }
        }
        if (info.canSearchSubtitles || info.canSyncSubtitle) {
            item(key = "subtitles-actions-divider") { Hairline(Modifier.padding(vertical = 8.dp)) }
            if (info.canSearchSubtitles) {
                item(key = "subtitles-search") {
                    ListRow(
                        stringResource(R.string.player_search_subtitles),
                        onSearch,
                        icon = Icons.Search,
                        leads = true,
                    )
                }
            }
            if (info.canSyncSubtitle) {
                item(key = "subtitles-sync") {
                    ListRow(
                        stringResource(R.string.subtitle_sync_entry),
                        onSync,
                        icon = Icons.Sync,
                        leads = true,
                    )
                }
            }
        }
        if (state.subtitleTracks.isNotEmpty()) {
            item(key = "subtitles-options-divider") { Hairline(Modifier.padding(vertical = 8.dp)) }
            item(key = "subtitles-delay") {
                StepperRow(
                    stringResource(R.string.player_delay),
                    info.subtitleDelayText,
                    info.subtitleDelayMoved,
                    { step -> signed.live.playerStepSubtitleDelay(step.bridge()) },
                )
            }
            item(key = "subtitles-size") {
                StepperRow(
                    stringResource(R.string.player_size),
                    info.subtitleScaleText,
                    info.subtitleScaleMoved,
                    { step -> signed.live.playerStepSubtitleScale(step.bridge()) },
                )
            }
            item(key = "subtitles-position") {
                StepperRow(
                    stringResource(R.string.player_position),
                    info.subtitlePositionText,
                    info.subtitlePositionMoved,
                    { step -> signed.live.playerStepSubtitlePosition(step.bridge()) },
                )
            }
        }
        if (info.secondSubtitleTracks.isNotEmpty()) {
            item(key = "subtitles-second-divider") { Hairline(Modifier.padding(vertical = 8.dp)) }
            item(key = "subtitles-second-label") { SectionLabel(stringResource(R.string.player_second_subtitle)) }
            items(info.secondSubtitleTracks, key = { "second-${it.index}" }) { track ->
                ListRow(
                    track.label,
                    {
                        signed.live.player(PlayerCommand.SetSecondSubtitle(track.index))
                        onClose()
                    },
                    line = track.detail,
                    chosen = track.index == state.secondSubtitle,
                )
            }
        }
    }
}
