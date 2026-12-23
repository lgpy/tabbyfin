package io.github.lgpy.tabbyfin.ui

import io.github.lgpy.tabbyfin.remembersFocus
import androidx.compose.runtime.remember
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.bridge.Card

/** A poster card in a phone grid: its title wraps to two lines, with its year line under. */
@Composable
fun GridItemCard(
    card: Card,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    onMenu: (() -> Unit)? = null,
) {
    val look = look
    val focus = remember { Focus() }
    Column(modifier.watches(focus).remembersFocus(card.id).combinedClickable(role = Role.Button, onLongClick = onMenu, onClick = onClick)) {
        CardPicture(card, landscape = false, Modifier.fillMaxWidth().ring(focus, Shapes.card, grows = true))
        Spacer(Modifier.height(if (tv) 16.dp else 6.dp))
        Text(card.title, style = Type.sm, minLines = 2, maxLines = 2, overflow = TextOverflow.Ellipsis)
        Spacer(Modifier.height(2.dp))
        Text(
            card.line.ifEmpty { " " },
            color = look.inkMuted,
            style = Type.xs,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** A card's quiet shape while its page is on its way. */
@Composable
fun GridPlaceholder(modifier: Modifier = Modifier) {
    val look = look
    Column(modifier) {
        Box(Modifier.fillMaxWidth().aspectRatio(POSTER).clip(Shapes.card).background(look.insetHover))
        Spacer(Modifier.height(6.dp))
        Text(" ", style = Type.sm, minLines = 2, maxLines = 2)
        Spacer(Modifier.height(2.dp))
        Text(" ", color = look.inkMuted, style = Type.xs, maxLines = 1)
    }
}
