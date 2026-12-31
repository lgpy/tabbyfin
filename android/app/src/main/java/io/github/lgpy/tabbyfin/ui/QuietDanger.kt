package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.material3.minimumInteractiveComponentSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp

/** A quiet button whose label is in the danger colour: leaving a group, stopping a cast. */
@Composable
fun QuietDangerButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val look = look
    Box(
        modifier
            .alpha(if (enabled) 1f else 0.5f)
            .focusRing(Shapes.control)
            .clip(Shapes.control)
            .background(look.surface)
            .border(1.dp, look.surfaceBorder, Shapes.control)
            .clickable(enabled, role = Role.Button, onClick = onClick)
            .heightIn(min = 48.dp)
            .padding(horizontal = 20.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(text, color = look.danger, style = Type.base, fontWeight = FontWeight.SemiBold)
    }
}

/** A muted underlined link under a panel: "Disconnect, and leave it playing". */
@Composable
fun SubtleButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val look = look
    Box(
        modifier
            .minimumInteractiveComponentSize()
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 12.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(text, color = look.inkMuted, style = Type.sm, textDecoration = TextDecoration.Underline)
    }
}
