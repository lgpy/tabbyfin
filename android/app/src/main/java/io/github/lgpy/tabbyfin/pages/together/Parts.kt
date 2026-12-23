package io.github.lgpy.tabbyfin.pages.together

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.bridge.CastNow
import io.github.lgpy.tabbyfin.bridge.StatusNote
import io.github.lgpy.tabbyfin.bridge.Tone
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import kotlinx.coroutines.delay

/** The colour a status dot takes for a tone. */
@Composable
fun toneColor(tone: Tone): Color = when (tone) {
    Tone.SUCCESS -> look.success
    Tone.WARNING -> look.warning
    Tone.MUTED -> look.inkMuted
}

/** The top of a panel: its title, an optional status dot and note, and a muted line under it. */
@Composable
fun PanelHeading(title: String, status: StatusNote?, description: String) {
    val look = look
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                title,
                Modifier.weight(1f),
                style = Type.lg,
                fontWeight = FontWeight.SemiBold,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            if (status != null) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(Modifier.size(8.dp).clip(CircleShape).background(toneColor(status.tone)))
                    Text(status.text, color = look.inkMuted, style = Type.sm, maxLines = 1)
                }
            }
        }
        Text(description, color = look.inkMuted, style = Type.sm)
    }
}

/** A section's overline inside a panel. */
@Composable
fun Overline(text: String, modifier: Modifier = Modifier) {
    val look = look
    Text(
        text.uppercase(),
        modifier.padding(horizontal = 16.dp, vertical = 4.dp),
        color = look.inkMuted,
        style = Type.xs,
        fontWeight = FontWeight.SemiBold,
    )
}

/**
 * The TV's position, carrying the last report on while it plays. Only the snapshot changes on a
 * seek or a new report; in between this ticks locally instead of asking for news each second.
 */
@Composable
fun rememberCastPosition(now: CastNow): Long {
    val started = remember(now) { System.nanoTime() }
    var position by remember(now) { mutableLongStateOf(now.positionMs.toLong()) }
    LaunchedEffect(now) {
        val base = now.positionMs.toLong()
        val end = now.durationMs?.toLong()
        if (!now.playing || now.paused) {
            position = base
            return@LaunchedEffect
        }
        while (true) {
            val elapsed = (System.nanoTime() - started) / 1_000_000L
            val value = base + elapsed
            position = if (end != null && end > 0) value.coerceAtMost(end) else value
            delay(250)
        }
    }
    return position
}

/** A time as the player writes it: "1:02:03", "4:05". */
fun timestamp(ms: Long): String {
    val total = (ms.coerceAtLeast(0)) / 1000
    val hours = total / 3600
    val minutes = (total % 3600) / 60
    val seconds = total % 60
    return if (hours > 0) {
        "$hours:${minutes.toString().padStart(2, '0')}:${seconds.toString().padStart(2, '0')}"
    } else {
        "$minutes:${seconds.toString().padStart(2, '0')}"
    }
}
