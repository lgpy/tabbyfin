package io.github.lgpy.tabbyfin.pages.menus

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.PlayerChapter
import io.github.lgpy.tabbyfin.bridge.PlayerCommand
import io.github.lgpy.tabbyfin.bridge.PlayerMenuData
import io.github.lgpy.tabbyfin.bridge.PlayerState
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.LANDSCAPE
import io.github.lgpy.tabbyfin.ui.Picture
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.SheetMessage
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look

/** The chapters with their pictures and start times; the one playing is marked. */
@Composable
fun ChaptersMenu(
    state: PlayerState,
    data: PlayerMenuData?,
    problem: String?,
    onRetry: () -> Unit,
    onClose: () -> Unit,
) {
    val signed = LocalSigned.current
    MenuSheet(stringResource(R.string.player_chapters), onClose, data, problem, onRetry) { info ->
        if (info.chapters.isEmpty()) {
            item(key = "chapters-empty") { SheetMessage(stringResource(R.string.player_no_chapters)) }
        } else {
            itemsIndexed(
                info.chapters,
                key = { index, chapter -> "chapter-${chapter.startMs}-$index" },
            ) { _, chapter ->
                ChapterRow(chapter) {
                    signed.live.player(PlayerCommand.SeekTo(chapter.startMs))
                    onClose()
                }
            }
        }
    }
}

@Composable
private fun ChapterRow(chapter: PlayerChapter, onClick: () -> Unit) {
    val look = look
    val image = chapter.image
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .padding(horizontal = 8.dp)
            .focusRing(Shapes.card)
            .clip(Shapes.card)
            .then(if (chapter.current) Modifier.background(look.brand.copy(alpha = 0.16f)) else Modifier)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { selected = chapter.current }
            .padding(8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier.width(96.dp).aspectRatio(LANDSCAPE).clip(Shapes.card).background(look.insetHover),
            contentAlignment = Alignment.Center,
        ) {
            if (image != null) {
                Picture(image, Modifier.fillMaxSize())
            } else {
                Icon(Icons.ViewList, null, Modifier.size(24.dp), tint = look.inkMuted)
            }
        }
        Column(Modifier.weight(1f)) {
            Text(
                chapter.name,
                color = if (chapter.current) look.brand else look.ink,
                style = Type.base,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Text(chapter.time, color = look.inkMuted, style = Type.sm)
        }
    }
}
