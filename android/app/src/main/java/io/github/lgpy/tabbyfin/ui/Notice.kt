package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

/** A compact message for a panel or sheet: an icon and a line, centred. */
@Composable
fun IconMessage(icon: ImageVector, text: String, modifier: Modifier = Modifier) {
    val look = look
    Column(
        modifier.fillMaxWidth().padding(vertical = 16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(
            Modifier.size(48.dp).clip(CircleShape).background(look.insetHover),
            contentAlignment = Alignment.Center,
        ) {
            Icon(icon, null, Modifier.size(26.dp), tint = look.inkMuted)
        }
        Text(text, color = look.inkMuted, style = Type.sm, textAlign = TextAlign.Center)
    }
}

/** A failure or warning inside a sheet: the kind's icon, then the message in the ink. */
@Composable
fun Notice(text: String, modifier: Modifier = Modifier) {
    val look = look
    Row(
        modifier
            .fillMaxWidth()
            .clip(Shapes.card)
            .background(look.danger.copy(alpha = 0.1f))
            .border(1.dp, look.danger, Shapes.card)
            .padding(horizontal = 12.dp, vertical = 9.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Icon(Icons.Error, null, Modifier.size(22.dp), tint = look.danger)
        Text(text, Modifier.weight(1f), color = look.ink, style = Type.base)
    }
}
