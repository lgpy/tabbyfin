package io.github.lgpy.tabbyfin.pages.item

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.Source
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.Sheet

/** Which of a version's tracks are being picked. */
enum class TrackPicker { AUDIO, SUBTITLES }

/** The audio track it plays with: the one picked, or the one it would start with. */
fun Source.audioLabel(picked: Int?): String? = audio.firstOrNull { it.index == (picked ?: defaultAudio) }?.label

fun Source.subtitleLabel(picked: Int?): String? = subtitles.firstOrNull { it.index == (picked ?: defaultSubtitle) }?.label

/** The audio or subtitle tracks of [source], to play it with another than it would start with. */
@Composable
fun TrackSheet(picker: TrackPicker, source: Source, picked: Int?, onPick: (Int?) -> Unit, onClose: () -> Unit) {
    val audio = picker == TrackPicker.AUDIO
    val tracks = if (audio) source.audio else source.subtitles
    val default = if (audio) source.defaultAudio else source.defaultSubtitle
    Sheet(stringResource(if (audio) R.string.player_audio else R.string.player_subtitles), onClose) {
        for (track in tracks) {
            ListRow(
                track.label,
                // The one it starts with anyway isn't a choice to hold it to.
                { onPick(track.index.takeUnless { it == default }) },
                line = track.detail,
                chosen = track.index == (picked ?: default),
            )
        }
    }
}
