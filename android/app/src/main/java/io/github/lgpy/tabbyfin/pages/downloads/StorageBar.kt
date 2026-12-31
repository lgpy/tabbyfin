package io.github.lgpy.tabbyfin.pages.downloads

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.ui.look

/** How much of the device's room the downloads take, with a sliver at least when there are some. */
@Composable
fun StorageBar(fraction: Float, taken: Boolean, modifier: Modifier = Modifier) {
    val look = look
    BoxWithConstraints(
        modifier.fillMaxWidth().height(6.dp).clip(CircleShape).background(look.surfaceBorder),
    ) {
        val sliver = if (taken && maxWidth > 0.dp) 6.dp / maxWidth else 0f
        val share = fraction.coerceIn(0f, 1f).coerceAtLeast(sliver)
        Box(
            Modifier.fillMaxWidth(share).fillMaxHeight().clip(CircleShape).background(look.brand),
        )
    }
}
