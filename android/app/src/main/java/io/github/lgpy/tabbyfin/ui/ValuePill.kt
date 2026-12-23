package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.minimumInteractiveComponentSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R

/** Where a filter value stands: off, included with a tick, or excluded with a minus. */
enum class PillMark { Off, Included, Excluded }

/**
 * A value in the library's genres and tags filter. A tap cycles its mark and a long press lets
 * it go; it is [label] to a screen reader as included or excluded.
 */
@Composable
fun ValuePill(
    text: String,
    mark: PillMark,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    onLongClick: (() -> Unit)? = null,
) {
    val look = look
    val (fill, ink, stroke) = when (mark) {
        PillMark.Off -> Triple(look.inset, look.ink, look.surfaceBorder)
        PillMark.Included -> Triple(look.brand, look.brandForeground, null)
        PillMark.Excluded -> Triple(look.inset, look.danger, look.danger)
    }
    val icon = when (mark) {
        PillMark.Off -> null
        PillMark.Included -> Icons.Check
        PillMark.Excluded -> Icons.Remove
    }
    val label = when (mark) {
        PillMark.Off -> text
        PillMark.Included -> stringResource(R.string.widget_included, text)
        PillMark.Excluded -> stringResource(R.string.widget_excluded, text)
    }
    Row(
        modifier
            .minimumInteractiveComponentSize()
            .focusRing(CircleShape)
            .clip(CircleShape)
            .background(fill)
            .then(if (stroke != null) Modifier.border(1.dp, stroke, CircleShape) else Modifier)
            .combinedClickable(role = Role.Button, onClick = onClick, onLongClick = onLongClick)
            .semantics {
                contentDescription = label
                selected = mark == PillMark.Included
            }
            .heightIn(min = 28.dp)
            .padding(horizontal = 12.dp, vertical = 7.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) Icon(icon, null, Modifier.size(16.dp), tint = ink)
        Text(text, color = ink, style = Type.sm, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
