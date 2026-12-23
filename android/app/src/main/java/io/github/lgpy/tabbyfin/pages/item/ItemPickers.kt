package io.github.lgpy.tabbyfin.pages.item

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.bridge.ItemPage as ItemPageData
import io.github.lgpy.tabbyfin.bridge.Source
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.Pill
import io.github.lgpy.tabbyfin.ui.Sheet
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look

private enum class Picker { VERSION, AUDIO, SUBTITLES }

/** The version, audio and subtitle pickers the page plays with. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ItemPickers(
    page: ItemPageData,
    selectedIndex: Int,
    source: Source,
    audio: Int?,
    subtitle: Int?,
    onVersion: (Int) -> Unit,
    onAudio: (Int?) -> Unit,
    onSubtitle: (Int?) -> Unit,
) {
    val defaultLabel = stringResource(R.string.media_info_default)
    var open by remember { mutableStateOf<Picker?>(null) }
    val audioLabel = source.audio.firstOrNull { it.index == audio }?.label ?: defaultLabel
    val subtitleLabel = source.subtitles.firstOrNull { it.index == subtitle }?.label ?: defaultLabel
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val limit = (maxWidth - Side * 2).coerceAtLeast(120.dp)
        FlowRow(
            Modifier.fillMaxWidth().padding(horizontal = Side),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (page.sources.size > 1) {
                PickerCell(R.string.item_version, source.name, limit) { open = Picker.VERSION }
            }
            if (source.audio.isNotEmpty()) {
                PickerCell(R.string.player_audio, audioLabel, limit) { open = Picker.AUDIO }
            }
            if (source.subtitles.isNotEmpty()) {
                PickerCell(R.string.player_subtitles, subtitleLabel, limit) { open = Picker.SUBTITLES }
            }
        }
    }
    val picker = open
    if (picker != null) {
        val title = stringResource(
            when (picker) {
                Picker.VERSION -> R.string.item_version
                Picker.AUDIO -> R.string.player_audio
                Picker.SUBTITLES -> R.string.player_subtitles
            },
        )
        Sheet(title, { open = null }) {
            when (picker) {
                Picker.VERSION -> page.sources.forEachIndexed { index, choice ->
                    ListRow(
                        choice.name,
                        { onVersion(index); open = null },
                        chosen = index == selectedIndex,
                    )
                }
                Picker.AUDIO -> {
                    ListRow(defaultLabel, { onAudio(null); open = null }, chosen = audio == null)
                    for (track in source.audio) {
                        ListRow(
                            track.label,
                            { onAudio(track.index); open = null },
                            chosen = audio == track.index,
                        )
                    }
                }
                Picker.SUBTITLES -> {
                    ListRow(defaultLabel, { onSubtitle(null); open = null }, chosen = subtitle == null)
                    for (track in source.subtitles) {
                        ListRow(
                            track.label,
                            { onSubtitle(track.index); open = null },
                            chosen = subtitle == track.index,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun PickerCell(label: Int, value: String, limit: Dp, onClick: () -> Unit) {
    val look = look
    Column(
        Modifier.widthIn(max = limit),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(stringResource(label), color = look.inkMuted, style = Type.xs)
        Pill(
            value,
            chosen = false,
            onClick = onClick,
            modifier = Modifier.widthIn(max = limit),
            trailing = Icons.ArrowDropDown,
        )
    }
}