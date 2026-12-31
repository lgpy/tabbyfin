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
import io.github.lgpy.tabbyfin.ui.SheetMessage
import io.github.lgpy.tabbyfin.ui.StepperRow

/** The audio tracks, and the audio delay. */
@Composable
fun AudioMenu(
    state: PlayerState,
    data: PlayerMenuData?,
    problem: String?,
    onRetry: () -> Unit,
    onClose: () -> Unit,
) {
    val signed = LocalSigned.current
    MenuSheet(stringResource(R.string.player_audio), onClose, data, problem, onRetry) { info ->
        if (state.audioTracks.isEmpty()) {
            item(key = "audio-empty") { SheetMessage(stringResource(R.string.player_no_audio_tracks)) }
        } else {
            items(state.audioTracks, key = { "audio-${it.index}" }) { track ->
                ListRow(
                    track.label,
                    {
                        signed.live.player(PlayerCommand.SetAudio(track.index))
                        onClose()
                    },
                    line = track.detail,
                    chosen = track.index == info.audioShown,
                )
            }
        }
        item(key = "audio-divider") { Hairline(Modifier.padding(vertical = 8.dp)) }
        item(key = "audio-delay") {
            StepperRow(
                stringResource(R.string.player_delay),
                info.audioDelayText,
                info.audioDelayMoved,
                { step -> signed.live.playerStepAudioDelay(step.bridge()) },
            )
        }
    }
}
