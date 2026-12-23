package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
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
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** A toolbar pill: inset with a hairline while off, brand while its filter is [on], truncating. */
@Composable
fun SelectPill(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    on: Boolean = false,
    trailing: ImageVector? = null,
) {
    val look = look
    val ink = if (on) look.brandForeground else look.ink
    Row(
        modifier
            .minimumInteractiveComponentSize()
            .focusRing(CircleShape)
            .clip(CircleShape)
            .background(if (on) look.brand else look.inset)
            .then(if (on) Modifier else Modifier.border(1.dp, look.surfaceBorder, CircleShape))
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { selected = on }
            .heightIn(min = 36.dp)
            .padding(horizontal = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(text, Modifier.weight(1f, fill = false), color = ink, style = Type.sm, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (trailing != null) Icon(trailing, null, Modifier.size(18.dp), tint = ink)
    }
}
