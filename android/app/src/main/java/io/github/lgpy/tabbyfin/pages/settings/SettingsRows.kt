package io.github.lgpy.tabbyfin.pages.settings

import io.github.lgpy.tabbyfin.ui.tv
import io.github.lgpy.tabbyfin.ui.remoteField
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.TopRoom
import io.github.lgpy.tabbyfin.bridge.ServerSaveState
import io.github.lgpy.tabbyfin.pages.CastButton
import io.github.lgpy.tabbyfin.pages.SyncPlayButton
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Hairline
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.ListSheet
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look

/** The solid top bar settings pages have in place of the floating top row. */
@Composable
fun SettingsTopBar(title: String, onBack: () -> Unit, onSearch: (() -> Unit)? = null) {
    val look = look
    Column(Modifier.fillMaxWidth().background(look.backdropTop)) {
        Row(
            Modifier
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
                .fillMaxWidth()
                .height(TopRoom)
                .padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            RoundButton(Icons.ArrowBack, stringResource(R.string.shell_back), onBack)
            Text(
                title,
                Modifier.weight(1f).padding(start = 8.dp),
                style = Type.lg,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            SyncPlayButton()
            CastButton()
            if (onSearch != null) {
                RoundButton(Icons.Search, stringResource(R.string.shell_search), onSearch)
            }
        }
        Hairline()
    }
}

/** A section's heading: its icon on an inset disc, its name at 2xl, the store as a tag, the
 * store's line on its first section and how saving to the server is going. */
@Composable
fun SettingsSectionHeading(
    section: SettingsSection,
    explain: Boolean,
    saves: ServerSavesState?,
    modifier: Modifier = Modifier,
) {
    val look = look
    val kept = when (section.store) {
        SettingsStore.Device -> null
        SettingsStore.Integrations -> R.string.settings_kept_in_integrations
        SettingsStore.Server -> R.string.settings_kept_on_server
    }
    Row(
        modifier.fillMaxWidth().padding(bottom = 20.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Box(
            Modifier.size(40.dp).clip(CircleShape).background(look.insetHover),
            contentAlignment = Alignment.Center,
        ) {
            Icon(section.icon, null, Modifier.size(20.dp), tint = look.brand)
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    stringResource(section.title),
                    Modifier.weight(1f, fill = false).semantics { heading() },
                    style = Type.xxl,
                    fontWeight = FontWeight.SemiBold,
                )
                Row(
                    Modifier.clip(CircleShape).background(look.insetHover).padding(horizontal = 10.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(section.store.icon, null, Modifier.size(14.dp), tint = look.brand)
                    Text(stringResource(section.store.title), color = look.inkMuted, style = Type.xs, maxLines = 1)
                }
            }
            if (explain && kept != null) {
                Text(stringResource(kept), color = look.inkMuted, style = Type.sm)
            }
            if (section.store == SettingsStore.Server && saves != null) {
                val state = saves.value
                if (state != null && state.busy) {
                    Text(stringResource(R.string.settings_saving), color = look.inkMuted, style = Type.sm)
                } else if (state != null && saves.baseSaved >= 0 && state.saved.toInt() > saves.baseSaved) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        Icon(Icons.CloudDone, null, Modifier.size(16.dp), tint = look.inkMuted)
                        Text(stringResource(R.string.settings_saved_to_server), color = look.inkMuted, style = Type.sm)
                    }
                }
            }
        }
    }
}

/** The page's search field: a 44-point pill, the search icon in it and a clear button while it
 * has text. */
@Composable
fun SettingsSearchField(
    value: String,
    onChange: (String) -> Unit,
    hint: String,
    modifier: Modifier = Modifier,
    focusRequester: FocusRequester? = null,
) {
    val look = look
    var focused by remember { mutableStateOf(false) }
    val touches = remember { MutableInteractionSource() }
    Box(modifier.fillMaxWidth().heightIn(min = 48.dp), contentAlignment = Alignment.CenterStart) {
        Row(
            Modifier
                .fillMaxWidth()
                .height(44.dp)
                .clip(Shapes.panel)
                .background(look.surface)
                .border(if (focused) 2.dp else 1.dp, if (focused) look.brand else look.surfaceBorder, Shapes.panel)
                .padding(start = 14.dp, end = 2.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Search, null, Modifier.size(20.dp), tint = look.inkMuted)
            Box(Modifier.weight(1f)) {
                if (value.isEmpty()) Text(hint, color = look.inkMuted, style = Type.base, maxLines = 1, overflow = TextOverflow.Ellipsis)
                BasicTextField(
                    value,
                    onChange,
                    Modifier
                        .fillMaxWidth()
                        .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
                        .remoteField(value.isEmpty())
                        .onFocusChanged { focused = it.isFocused }
                        .semantics { contentDescription = hint },
                    singleLine = true,
                    textStyle = Type.base.copy(color = look.ink),
                    cursorBrush = SolidColor(look.brand),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search, showKeyboardOnFocus = !tv),
                    keyboardActions = KeyboardActions(onSearch = { onChange(value) }),
                    interactionSource = touches,
                ) {
                    if (value.isEmpty() && hint.isNotEmpty()) {
                        // The hint is drawn above; the field keeps its caret space.
                        Box(Modifier.fillMaxWidth())
                    } else {
                        Box(Modifier.fillMaxWidth()) { it() }
                    }
                }
            }
            if (value.isNotEmpty()) {
                RoundButton(
                    Icons.Close,
                    stringResource(R.string.library_clear),
                    {
                        onChange("")
                        focusRequester?.requestFocus()
                    },
                    size = 32.dp,
                    iconSize = 18.dp,
                    frosted = false,
                )
            }
        }
    }
}

/** A store's name over its sections. */
@Composable
fun StoreOverline(store: SettingsStore, modifier: Modifier = Modifier) {
    Text(
        stringResource(store.title).uppercase(),
        modifier.padding(horizontal = 4.dp, vertical = 6.dp),
        color = look.inkMuted,
        style = Type.xs,
    )
}

/** A section in the list: icon, name, chevron and a hairline from the name's edge. */
@Composable
fun SectionEntry(section: SettingsSection, last: Boolean, onClick: () -> Unit) {
    val look = look
    val touches = remember { MutableInteractionSource() }
    val pressed by touches.collectIsPressedAsState()
    val name = stringResource(section.title)
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 48.dp)
                .focusRing(Shapes.card)
                .clip(Shapes.card)
                .then(if (pressed) Modifier.background(look.insetHover) else Modifier)
                .clickable(interactionSource = touches, indication = null, role = Role.Button, onClick = onClick)
                .padding(vertical = 12.dp)
                .semantics(mergeDescendants = true) { contentDescription = name },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.width(42.dp), contentAlignment = Alignment.CenterStart) {
                Icon(section.icon, null, Modifier.size(20.dp), tint = look.brand)
            }
            Text(name, Modifier.weight(1f), color = look.ink, style = Type.base)
            Icon(Icons.ChevronRight, null, Modifier.size(20.dp), tint = look.inkMuted)
        }
        if (!last) {
            Box(Modifier.padding(start = 42.dp).fillMaxWidth().height(1.dp).background(look.surfaceBorder))
        }
    }
}

/** The undo button of a setting that's off its default. */
@Composable
fun ResetButton(onReset: () -> Unit) {
    RoundButton(
        Icons.Undo,
        stringResource(R.string.settings_reset_default),
        onReset,
        size = 36.dp,
        iconSize = 18.dp,
    )
}

/** A row's frame: label, the words under it and an optional folder, with a control at the right
 * or, when [wide], below the text at the right. A hairline sits under it. */
@Composable
fun SettingRow(
    label: String?,
    modifier: Modifier = Modifier,
    words: String? = null,
    folder: String? = null,
    note: String? = null,
    reset: (() -> Unit)? = null,
    wide: Boolean = false,
    control: @Composable () -> Unit = {},
) {
    val look = look
    Column(modifier.fillMaxWidth()) {
        Row(
            Modifier.fillMaxWidth().padding(vertical = 14.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                if (!label.isNullOrEmpty()) Text(label, color = look.ink, style = Type.base)
                if (!words.isNullOrEmpty()) Text(words, color = look.inkMuted, style = Type.sm)
                if (!folder.isNullOrEmpty()) {
                    Text(
                        folder,
                        color = look.inkMuted,
                        style = Type.xs,
                        fontFamily = FontFamily.Monospace,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (!note.isNullOrEmpty()) {
                    Text(note, color = look.inkMuted, style = Type.xs)
                }
            }
            if (!wide) {
                if (reset != null) ResetButton(reset)
                control()
            }
        }
        if (wide) {
            Row(
                Modifier.fillMaxWidth().padding(bottom = 14.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (reset != null) ResetButton(reset)
                control()
            }
        }
        Hairline()
    }
}

/** A quiet emphasis link inside a note. */
@Composable
fun LinkText(text: String, onClick: () -> Unit) {
    Text(
        text,
        Modifier
            .heightIn(min = 48.dp)
            .focusRing(Shapes.card)
            .clip(Shapes.card)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 4.dp, vertical = 14.dp),
        color = look.brand,
        style = Type.sm,
        fontWeight = FontWeight.SemiBold,
    )
}

/** A paragraph that isn't a setting, with an optional link to a section. */
@Composable
fun SettingNote(words: String, linkLabel: String? = null, onLink: (() -> Unit)? = null) {
    Column(Modifier.fillMaxWidth()) {
        Column(Modifier.fillMaxWidth().padding(vertical = 14.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(words, color = look.inkMuted, style = Type.sm)
            if (linkLabel != null && onLink != null) LinkText(linkLabel, onLink)
        }
        Hairline()
    }
}

/** A picker pill as a row's control: the current value and a caret, named by its row. */
@Composable
fun PickerPill(label: String, value: String, onClick: () -> Unit, enabled: Boolean = true) {
    val look = look
    Box(
        Modifier
            .widthIn(max = 190.dp)
            .heightIn(min = 48.dp)
            .focusRing(Shapes.control)
            .clip(Shapes.control)
            .clickable(enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = "$label: $value" },
        contentAlignment = Alignment.CenterEnd,
    ) {
        Row(
            Modifier
                .height(36.dp)
                .widthIn(max = 190.dp)
                .clip(Shapes.control)
                .background(look.inset)
                .border(1.dp, look.surfaceBorder, Shapes.control)
                .padding(horizontal = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(value, Modifier.weight(1f, fill = false), color = if (enabled) look.ink else look.inkMuted, style = Type.sm, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Icon(Icons.ArrowDropDown, null, Modifier.size(18.dp), tint = look.inkMuted)
        }
    }
}

@Composable
fun SettingPickerRow(
    label: String,
    value: String,
    words: String? = null,
    reset: Boolean = false,
    enabled: Boolean = true,
    onReset: (() -> Unit)? = null,
    onPick: () -> Unit,
) {
    SettingRow(
        label,
        words = words,
        reset = if (reset && onReset != null) onReset else null,
    ) {
        PickerPill(label, value, onPick, enabled)
    }
}

@Composable
fun SettingSwitchRow(
    label: String,
    checked: Boolean,
    onChange: (Boolean) -> Unit,
    words: String? = null,
    reset: Boolean = false,
    enabled: Boolean = true,
    onReset: (() -> Unit)? = null,
) {
    val look = look
    SettingRow(
        label,
        words = words,
        reset = if (reset && onReset != null) onReset else null,
    ) {
        Switch(
            checked,
            { onChange(it) },
            Modifier.semantics { contentDescription = label },
            enabled = enabled,
            colors = SwitchDefaults.colors(
                checkedThumbColor = look.brandForeground,
                checkedTrackColor = look.brand,
                uncheckedThumbColor = look.inkMuted,
                uncheckedTrackColor = look.inset,
                uncheckedBorderColor = look.surfaceBorder,
            ),
        )
    }
}

@Composable
fun SettingInfoRow(label: String, value: String) {
    val look = look
    SettingRow(label) {
        Text(
            value,
            color = look.inkMuted,
            style = Type.sm,
            textAlign = TextAlign.End,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
fun SettingFolderRow(
    label: String,
    description: String?,
    detail: String?,
    folder: String,
    note: String? = null,
    control: @Composable () -> Unit,
) {
    SettingRow(
        label,
        words = if (!description.isNullOrEmpty()) description else detail,
        folder = folder,
        note = note,
    ) { control() }
}

/** A row that opens something, with a chevron instead of a control. */
@Composable
fun SettingActionRow(label: String, words: String? = null, onClick: () -> Unit) {
    val look = look
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 48.dp)
                .clickable(role = Role.Button, onClick = onClick)
                .padding(vertical = 14.dp)
                .semantics(mergeDescendants = true) { role = Role.Button },
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(label, color = look.ink, style = Type.base)
                if (!words.isNullOrEmpty()) Text(words, color = look.inkMuted, style = Type.sm)
            }
            Icon(Icons.ChevronRight, null, Modifier.size(20.dp), tint = look.inkMuted)
        }
        Hairline()
    }
}

/** A button on a row (Clear, Open folder), quiet and at least 48 points. */
@Composable
fun RowButton(text: String, onClick: () -> Unit, enabled: Boolean = true, busy: Boolean = false) {
    Button(
        text,
        onClick,
        kind = Kind.Quiet,
        enabled = enabled && !busy,
        busy = busy,
    )
}

/** One choice of a picker sheet. */
data class SettingsChoice<T>(val value: T, val label: String)

/** A short picker as a sheet of rows with a tick on the current choice. */
@Composable
fun <T> ChoiceSheet(
    title: String,
    choices: List<SettingsChoice<T>>,
    current: T,
    onPick: (T) -> Unit,
    onClose: () -> Unit,
) {
    ListSheet(title, onClose) {
        items(choices.size, key = { index -> index }) { index ->
            val choice = choices[index]
            ListRow(choice.label, { onPick(choice.value); onClose() }, chosen = choice.value == current)
        }
    }
}

/** The row under a sheet's title that a sheet of rows can't show: a muted notice. */
@Composable
fun Notice(text: String, danger: Boolean = false, modifier: Modifier = Modifier) {
    val look = look
    Box(
        modifier
            .fillMaxWidth()
            .clip(Shapes.card)
            .background(if (danger) look.danger.copy(alpha = 0.12f) else look.inset)
            .padding(horizontal = 12.dp, vertical = 10.dp),
    ) {
        Text(text, color = if (danger) look.danger else look.inkMuted, style = Type.sm)
    }
}

