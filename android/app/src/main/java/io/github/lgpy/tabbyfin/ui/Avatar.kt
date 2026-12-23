package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

private val Pastels = listOf(
    Color(0xffd9c2f0),
    Color(0xffc3cdf5),
    Color(0xfff4c2d7),
    Color(0xffc2ebd5),
    Color(0xfff6d5bb),
)
private val PastelInk = Color(0xff1d1230)

/** A person's initial on the pastel their name picks, when they have no picture. */
@Composable
fun Avatar(name: String, modifier: Modifier = Modifier, size: Dp = 64.dp) {
    val initial = name.trim().firstOrNull()?.uppercaseChar()?.toString() ?: "?"
    val colour = Pastels[Math.floorMod(name.hashCode(), Pastels.size)]
    Box(modifier.size(size).clip(CircleShape).background(colour), contentAlignment = Alignment.Center) {
        Text(initial, color = PastelInk, style = Type.xl, fontWeight = FontWeight.SemiBold)
    }
}