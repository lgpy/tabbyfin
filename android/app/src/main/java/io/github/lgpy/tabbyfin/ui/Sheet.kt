package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.layout.widthIn
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.runtime.remember
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog

/** A menu or a panel from the bottom of the screen. Compose it while it's open. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Sheet(title: String?, onClose: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val look = look
    if (tv) {
        return SidePanel(onClose) {
            Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 6.dp)) {
                if (title != null) PanelTitle(title)
                content()
            }
        }
    }
    ModalBottomSheet(
        onDismissRequest = onClose,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        sheetMaxWidth = 560.dp,
        shape = Shapes.sheet,
        containerColor = look.surface,
        contentColor = look.ink,
        scrimColor = look.scrim,
        dragHandle = {
            Box(
                Modifier
                    .padding(top = 10.dp, bottom = 6.dp)
                    .size(32.dp, 4.dp)
                    .clip(CircleShape)
                    .background(look.inkMuted.copy(alpha = 0.5f)),
            )
        },
    ) {
        // The sheet is a window of its own, which has the look again.
        Themed(look) {
            Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 8.dp).padding(bottom = 8.dp)) {
                if (title != null) {
                    Text(
                        title,
                        Modifier.padding(horizontal = 16.dp, vertical = 8.dp).semantics { heading() },
                        style = Type.lg,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                content()
            }
        }
    }
}

/** The title of a panel. */
@Composable
internal fun PanelTitle(text: String) {
    Text(
        text,
        Modifier.padding(horizontal = 16.dp, vertical = 8.dp).semantics { heading() },
        style = Type.xl,
        fontWeight = FontWeight.SemiBold,
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
    )
}

/**
 * A row of a menu or a list: an icon, words with a quieter line under them, and at its end a
 * value, a tick (or [mark]) when it's [chosen], or [end].
 */
@Composable
fun ListRow(
    text: String,
    onClick: (() -> Unit)?,
    modifier: Modifier = Modifier,
    icon: ImageVector? = null,
    line: String? = null,
    value: String? = null,
    chosen: Boolean = false,
    mark: ImageVector = Icons.Check,
    /** What [mark] says to a screen reader, when it's more than a tick. */
    markLabel: String? = null,
    danger: Boolean = false,
    enabled: Boolean = true,
    /** It opens something further. */
    leads: Boolean = false,
    end: (@Composable () -> Unit)? = null,
) {
    val look = look
    val ink = if (danger) look.danger else look.ink
    val start = remember { FocusRequester() }
    if (tv && chosen && LocalStartsOnChosen.current) LaunchedEffect(Unit) { runCatching { start.requestFocus() } }
    Row(
        modifier
            .fillMaxWidth()
            .focusRequester(start)
            .alpha(if (enabled) 1f else 0.5f)
            .focusRing(Shapes.card)
            .clip(Shapes.card)
            .then(if (onClick != null) Modifier.clickable(enabled, role = Role.Button, onClick = onClick) else Modifier)
            .heightIn(min = 56.dp)
            .padding(horizontal = 16.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) Icon(icon, null, Modifier.size(24.dp), tint = if (danger) look.danger else look.inkMuted)
        Column(Modifier.weight(1f)) {
            Text(text, color = ink, style = Type.base)
            if (!line.isNullOrEmpty()) Text(line, color = look.inkMuted, style = Type.sm)
        }
        if (value != null) {
            Text(
                value,
                // At the row's end, whatever its length; a long one leaves the words their half.
                Modifier.widthIn(max = 190.dp),
                color = look.inkMuted,
                style = Type.sm,
                textAlign = TextAlign.End,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (chosen) Icon(mark, markLabel, Modifier.size(24.dp), tint = look.brand)
        if (leads) Icon(Icons.ChevronRight, null, Modifier.size(24.dp), tint = look.inkMuted)
        end?.invoke()
    }
}

/** A row that is on or off. */
@Composable
fun SwitchRow(
    text: String,
    on: Boolean,
    onChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    line: String? = null,
    enabled: Boolean = true,
) {
    val look = look
    ListRow(text, { onChange(!on) }, modifier, line = line, enabled = enabled) {
        Switch(
            on,
            // The row takes the press.
            onCheckedChange = null,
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

/** A group of rows on a surface of their own, under a small title. */
@Composable
fun Panel(title: String?, modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    val look = look
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (title != null) {
            Text(
                title.uppercase(),
                Modifier.padding(horizontal = 4.dp).semantics { heading() },
                color = look.inkMuted,
                style = Type.xs,
                fontWeight = FontWeight.SemiBold,
            )
        }
        Column(Modifier.fillMaxWidth().clip(Shapes.panel).background(look.surface).padding(8.dp), content = content)
    }
}

/** A thin line between groups of rows. */
@Composable
fun Hairline(modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth().height(1.dp).background(look.surfaceBorder))
}

/** Asks before something that can't be undone. */
@Composable
fun Confirm(
    title: String,
    words: String,
    action: String,
    onConfirm: () -> Unit,
    onClose: () -> Unit,
    cancel: String,
    danger: Boolean = true,
) {
    val look = look
    Dialog(onDismissRequest = onClose) {
        Themed(look) {
            Column(
                Modifier.clip(Shapes.panel).background(look.surface).holdsFocus().padding(24.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Text(title, style = Type.lg, fontWeight = FontWeight.SemiBold)
                Text(words, color = look.inkMuted, style = Type.base)
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Button(cancel, onClose, Modifier.weight(1f), kind = Kind.Quiet)
                    Button(action, onConfirm, Modifier.weight(1f), kind = if (danger) Kind.Danger else Kind.Main)
                }
            }
        }
    }
}
