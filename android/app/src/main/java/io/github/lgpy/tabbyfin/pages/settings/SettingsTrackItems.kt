package io.github.lgpy.tabbyfin.pages.settings

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.Navigator
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Route
import io.github.lgpy.tabbyfin.bridge.DeviceChange
import io.github.lgpy.tabbyfin.bridge.SettingsTrackMedia
import io.github.lgpy.tabbyfin.bridge.SettingsTrackPreference
import io.github.lgpy.tabbyfin.bridge.TrackLanguagePicker
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Field
import io.github.lgpy.tabbyfin.ui.Hairline
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.ListSheet
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look

@Composable
private fun TrackOpener(picker: TrackLanguagePicker, onClick: () -> Unit) {
    val look = look
    val default = stringResource(R.string.settings_track_language_server)
    val short = stringResource(R.string.settings_track_language_jellyfin_short)
    val audio = if (picker.audioLabel == default) short else picker.audioLabel
    val subtitles = if (picker.subtitlesLabel == default) short else picker.subtitlesLabel
    Box(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .focusRing(Shapes.control)
            .clip(Shapes.control)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = picker.summary },
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .height(44.dp)
                .clip(Shapes.control)
                .background(look.inset)
                .border(1.dp, look.surfaceBorder, Shapes.control)
                .padding(horizontal = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                Modifier.weight(1f),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.VolumeUp, null, Modifier.size(18.dp), tint = look.inkMuted)
                Text(audio, style = Type.sm, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Box(Modifier.width(1.dp).height(20.dp).background(look.surfaceBorder))
            Row(
                Modifier.weight(1f).padding(start = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Subtitles, null, Modifier.size(18.dp), tint = look.inkMuted)
                Text(subtitles, style = Type.sm, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Icon(Icons.ArrowDropDown, null, Modifier.size(18.dp), tint = look.inkMuted)
        }
    }
}

@Composable
private fun TrackPickerSheet(
    title: String,
    picker: TrackLanguagePicker,
    detail: String?,
    onPick: (Boolean, SettingsTrackPreference) -> Unit,
    onClose: () -> Unit,
) {
    val look = look
    var search by remember { mutableStateOf("") }
    ListSheet(title, onClose) {
        item(key = "help") {
            Text(
                stringResource(R.string.settings_track_languages_picker_help),
                Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
                color = look.inkMuted,
                style = Type.sm,
            )
        }
        item(key = "search") {
            Field(
                search,
                { search = it },
                stringResource(R.string.settings_track_languages_search),
                Modifier.padding(horizontal = 8.dp, vertical = 4.dp).fillMaxWidth(),
                hint = stringResource(R.string.settings_track_languages_search),
                showLabel = false,
                icon = Icons.Search,
                clears = true,
            )
        }
        item(key = "columns") {
            Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp)) {
                Text(
                    stringResource(R.string.settings_track_languages_column_audio),
                    Modifier.weight(1f),
                    color = look.inkMuted,
                    style = Type.xs,
                )
                Text(
                    stringResource(R.string.settings_track_languages_column_subtitles),
                    Modifier.weight(1f),
                    color = look.inkMuted,
                    style = Type.xs,
                )
            }
        }
        val filter = search.trim().lowercase()
        val filtered = picker.rows.withIndex().filter { (_, row) ->
            filter.isEmpty() || row.label.lowercase().contains(filter)
        }
        if (filtered.isEmpty()) {
            item(key = "none") {
                Text(
                    stringResource(R.string.menu_no_matches, search.trim()),
                    Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                    color = look.inkMuted,
                    style = Type.sm,
                )
            }
        }
        var painted = false
        for ((index, row) in filtered) {
            if (row.separated && painted) {
                item(key = "sep-$index") { Hairline() }
            }
            painted = true
            item(key = "row-$index") {
                val rowDetail = if (index == 0) detail else null
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f).padding(start = 8.dp)) {
                        Text(row.label, color = look.ink, style = Type.base)
                        if (!rowDetail.isNullOrEmpty()) {
                            Text(rowDetail, color = look.inkMuted, style = Type.xs)
                        }
                    }
                    RoundButton(
                        Icons.VolumeUp,
                        stringResource(R.string.settings_track_languages_use_audio, row.label),
                        { onPick(true, row.preference) },
                        on = row.audioSelected,
                        enabled = row.audioEnabled,
                    )
                    RoundButton(
                        Icons.Subtitles,
                        stringResource(R.string.settings_track_languages_use_subtitles, row.label),
                        { onPick(false, row.preference) },
                        on = row.subtitlesSelected,
                        enabled = row.subtitlesEnabled,
                    )
                }
            }
        }
        item(key = "done") {
            Button(
                stringResource(R.string.settings_track_languages_done),
                onClose,
                Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 10.dp),
                kind = Kind.Main,
            )
        }
    }
}

private fun mediaLabel(kind: SettingsTrackMedia): Int = when (kind) {
    SettingsTrackMedia.MOVIE -> R.string.settings_movie_tracks
    SettingsTrackMedia.SERIES -> R.string.settings_series_tracks
    SettingsTrackMedia.ANIME -> R.string.settings_anime_tracks
}

private fun mediaDescription(kind: SettingsTrackMedia): Int = when (kind) {
    SettingsTrackMedia.MOVIE -> R.string.settings_movie_tracks_description
    SettingsTrackMedia.SERIES -> R.string.settings_series_tracks_description
    SettingsTrackMedia.ANIME -> R.string.settings_anime_tracks_description
}

internal fun LazyListScope.trackLanguageItems(
    context: Context,
    query: String,
    controllers: SettingsControllers,
    save: (DeviceChange) -> Unit,
    navigator: Navigator,
) {
    val track = controllers.trackLanguages ?: return
    rowItem(SettingsSection.TrackLanguages, R.string.settings_known_languages, context, query) {
        val label = stringResource(R.string.settings_known_languages)
        val words = stringResource(R.string.settings_known_languages_description)
        var menu by remember { mutableStateOf<List<io.github.lgpy.tabbyfin.bridge.KnownLanguageChoice>?>(null) }
        SettingRow(label, words = words) {
            PickerPill(label, track.knownSummary, onClick = { menu = track.knownChoices })
        }
        val open = menu
        if (open != null) {
            ListSheet(label, { menu = null }) {
                val known = controllers.trackLanguages?.known.orEmpty().toSet()
                for ((index, choice) in open.withIndex()) {
                    if (choice.separated) item(key = "sep-$index") { Hairline() }
                    item(key = "known-${choice.code}") {
                        val on = known.contains(choice.code)
                        ListRow(
                            choice.label,
                            { save(DeviceChange.TrackKnown(choice.code)) },
                            icon = if (on) Icons.CheckBox else Icons.CheckBoxOutlineBlank,
                        )
                    }
                }
            }
        }
    }
    if (!SettingsSearch.active(query) ||
        SettingsSearch.showsText(
            context,
            SettingsSection.TrackLanguages,
            query,
            description = context.getString(R.string.settings_track_languages_note),
        )
    ) {
        item(key = "track-note") {
            SettingNote(
                stringResource(R.string.settings_track_languages_note),
                linkLabel = stringResource(R.string.settings_section_languages),
                onLink = { navigator.open(Route.Settings(SettingsSection.Languages.key)) },
            )
        }
    }
    for (picker in track.media) {
        val label = mediaLabel(picker.kind)
        val description = mediaDescription(picker.kind)
        rowItem(SettingsSection.TrackLanguages, label, context, query) {
            var open by remember { mutableStateOf(false) }
            val labelText = stringResource(label)
            SettingRow(
                labelText,
                words = stringResource(description),
                reset = if (picker.reset) {
                    { save(DeviceChange.TrackReset(picker.kind)) }
                } else {
                    null
                },
                wide = true,
            ) {
                TrackOpener(picker) { open = true }
            }
            if (open) {
                TrackPickerSheet(
                    labelText,
                    picker,
                    controllers.trackDetail.detail,
                    onPick = { audio, preference ->
                        save(DeviceChange.TrackDefault(picker.kind, audio, preference))
                    },
                    onClose = { open = false },
                )
            }
        }
    }
}
