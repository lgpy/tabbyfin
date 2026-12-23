package io.github.lgpy.tabbyfin.pages.item

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.Source
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.Sheet
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look

/** What the version picked on the item page is made of, section by section. */
@Composable
fun MediaInfoSheet(source: Source, onClose: () -> Unit) {
    val media = source.media
    Sheet(stringResource(R.string.media_info), onClose) {
        Text(
            media.subtitle,
            Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
            color = look.inkMuted,
            style = Type.sm,
        )
        if (media.sections.isEmpty()) {
            Text(
                stringResource(R.string.media_info_none),
                Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                color = look.inkMuted,
                style = Type.base,
            )
        }
        for (section in media.sections) {
            Column(
                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    section.name,
                    Modifier.semantics { heading() },
                    color = look.inkMuted,
                    style = Type.xs,
                    fontWeight = FontWeight.SemiBold,
                )
                for (line in section.lines) {
                    Text(line, color = look.ink, style = Type.sm)
                }
            }
        }
        Button(
            stringResource(R.string.player_close),
            onClose,
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp),
            kind = Kind.Quiet,
        )
    }
}