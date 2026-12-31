package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** A small static tag: a quiet pill that isn't a button. */
@Composable
fun Tag(text: String, modifier: Modifier = Modifier) {
    val look = look
    Box(
        modifier
            .clip(CircleShape)
            .background(look.inset)
            .border(1.dp, look.surfaceBorder, CircleShape)
            .padding(horizontal = 10.dp, vertical = 4.dp),
    ) {
        Text(text, color = look.inkMuted, style = Type.xs, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}