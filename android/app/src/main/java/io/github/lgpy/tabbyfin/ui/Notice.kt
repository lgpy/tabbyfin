package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R

/** What a notice in a form says or warns of. */
enum class NoticeTone { Info, Success, Warning, Danger }

/** An inline notice in a form: a tinted box with the kind's icon and words. */
@Composable
fun Notice(words: String, tone: NoticeTone = NoticeTone.Danger, modifier: Modifier = Modifier) {
    val look = look
    val (icon, tint, kind) = when (tone) {
        NoticeTone.Info -> Triple(Icons.Info, look.brand, R.string.widget_information)
        NoticeTone.Success -> Triple(Icons.CheckCircle, look.success, R.string.widget_success)
        NoticeTone.Warning -> Triple(Icons.Warning, look.warning, R.string.widget_warning)
        NoticeTone.Danger -> Triple(Icons.Error, look.danger, R.string.widget_error)
    }
    Row(
        modifier
            .fillMaxWidth()
            .clip(Shapes.control)
            .background(tint.copy(alpha = 0.12f))
            .border(1.dp, tint.copy(alpha = 0.4f), Shapes.control)
            .padding(horizontal = 12.dp, vertical = 8.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, stringResource(kind), Modifier.size(20.dp), tint = tint)
        Text(words, color = look.ink, style = Type.sm)
    }
}

/** A muted line with a spinner: something the form is waiting on. */
@Composable
fun Waiting(words: String, modifier: Modifier = Modifier) {
    Row(
        modifier.semantics { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Spinner(16.dp, look.inkMuted)
        Text(words, color = look.inkMuted, style = Type.sm)
    }
}
