package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** The pastels behind an account's initial, from the desktop's theme tokens. */
private val AVATARS = listOf(
    Color(0xffc396e7),
    Color(0xff9a8ee9),
    Color(0xffec9ab0),
    Color(0xff8fd3b6),
    Color(0xfff2b48c),
)
private val AVATAR_INK = Color(0xff1d1230)

/** A person as a pastel circle with their initial: decoration, named by the row around it. */
@Composable
fun Avatar(name: String, modifier: Modifier = Modifier, size: Dp = 36.dp, style: TextStyle = Type.base) {
    val initial = remember(name) { name.trim().firstOrNull()?.uppercase() ?: "?" }
    val colour = remember(name) { AVATARS[Math.floorMod(name.hashCode(), AVATARS.size)] }
    Box(
        modifier.size(size).clip(CircleShape).background(colour).clearAndSetSemantics {},
        contentAlignment = Alignment.Center,
    ) {
        Text(initial, color = AVATAR_INK, style = style)
    }
}
