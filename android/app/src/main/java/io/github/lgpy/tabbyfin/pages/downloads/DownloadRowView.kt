package io.github.lgpy.tabbyfin.pages.downloads

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.painter.ColorPainter
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import coil3.request.ImageRequest
import coil3.request.crossfade
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.CardKind
import io.github.lgpy.tabbyfin.bridge.DownloadPhase
import io.github.lgpy.tabbyfin.bridge.DownloadRow
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.icon
import io.github.lgpy.tabbyfin.ui.look
import java.io.File

/** One download as a surface card: its picture, words, state and the buttons for it. */
@Composable
fun DownloadRowView(
    row: DownloadRow,
    /** Under its show's and season's heading. */
    grouped: Boolean,
    online: Boolean,
    onOpen: () -> Unit,
    onPlay: () -> Unit,
    onPause: () -> Unit,
    onResume: () -> Unit,
    onCancel: () -> Unit,
    onRetry: () -> Unit,
    onRemove: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val look = look
    val width = if (row.card.kind == CardKind.EPISODE) 100.dp else 51.dp
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 80.dp)
            .focusRing(Shapes.card)
            .clip(Shapes.card)
            .background(look.surface)
            .border(1.dp, look.surfaceBorder, Shapes.card)
            .then(
                if (online) {
                    Modifier.clickable(role = Role.Button, onClick = onOpen)
                } else {
                    Modifier
                },
            )
            .semantics { row.message?.let { stateDescription = it } }
            .padding(start = 12.dp, top = 12.dp, end = 4.dp, bottom = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        DownloadPicture(row, Modifier.size(width, if (row.card.kind == CardKind.EPISODE) 56.dp else 76.dp))
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(row.episode?.takeIf { grouped } ?: row.title, style = Type.base, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (row.detail.isNotEmpty()) {
                Text(row.detail, color = look.inkMuted, style = Type.sm, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            StateLine(row)
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            when (row.phase) {
                DownloadPhase.DONE -> {
                    ActionButton(Icons.PlayArrow, stringResource(R.string.downloads_action_play), onPlay)
                    ActionButton(Icons.DeleteOutline, stringResource(R.string.downloads_delete), onRemove)
                }
                DownloadPhase.FAILED -> {
                    ActionButton(Icons.Refresh, stringResource(R.string.downloads_action_retry), onRetry)
                    ActionButton(Icons.Close, stringResource(R.string.downloads_action_remove_queued), onRemove)
                }
                DownloadPhase.PAUSED -> {
                    ActionButton(Icons.PlayArrow, stringResource(R.string.downloads_resume), onResume)
                    ActionButton(Icons.Close, stringResource(R.string.downloads_action_cancel), onCancel)
                }
                DownloadPhase.QUEUED, DownloadPhase.DOWNLOADING -> {
                    ActionButton(Icons.Pause, stringResource(R.string.downloads_pause), onPause)
                    ActionButton(Icons.Close, stringResource(R.string.downloads_action_cancel), onCancel)
                }
            }
        }
    }
}

@Composable
private fun ActionButton(icon: ImageVector, label: String, onClick: () -> Unit) {
    RoundButton(icon, label, onClick, size = 40.dp, iconSize = 20.dp, frosted = false)
}

@Composable
private fun StateLine(row: DownloadRow) {
    val look = look
    when (row.phase) {
        DownloadPhase.DONE -> Marked(Icons.CheckCircle, row.status, look.success)
        DownloadPhase.FAILED -> Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Marked(Icons.ErrorOutline, row.status, look.danger)
            row.message?.let { Text(it, color = look.inkMuted, style = Type.xs, maxLines = 3, overflow = TextOverflow.Ellipsis) }
        }
        DownloadPhase.DOWNLOADING -> Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                Modifier.weight(1f).height(4.dp).clip(CircleShape).background(look.surfaceBorder),
            ) {
                Box(
                    Modifier.fillMaxWidth(row.fraction ?: 0f).fillMaxHeight().clip(CircleShape).background(look.brand),
                )
            }
            Spacer(Modifier.width(8.dp))
            Text(row.status, color = look.inkMuted, style = Type.xs, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        DownloadPhase.QUEUED, DownloadPhase.PAUSED ->
            Text(row.status, color = look.inkMuted, style = Type.sm, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun Marked(icon: ImageVector, words: String, color: androidx.compose.ui.graphics.Color) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Icon(icon, null, Modifier.size(16.dp), tint = color)
        Text(words, color = color, style = Type.sm, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun DownloadPicture(row: DownloadRow, modifier: Modifier) {
    val look = look
    val context = LocalContext.current
    val placeholder = remember(look.insetHover) { ColorPainter(look.insetHover) }
    val data = remember(row.posterPath, row.picture) {
        row.posterPath?.let(::File) ?: row.picture
    }
    Box(modifier.clip(Shapes.card).background(look.insetHover), contentAlignment = Alignment.Center) {
        if (data == null) {
            Icon(row.card.kind.icon, null, Modifier.size(32.dp), tint = look.inkMuted)
        } else {
            AsyncImage(
                model = remember(data, context, look.still) {
                    ImageRequest.Builder(context).data(data).crossfade(!look.still).build()
                },
                contentDescription = null,
                modifier = Modifier.fillMaxSize(),
                placeholder = placeholder,
                error = placeholder,
                fallback = placeholder,
                contentScale = ContentScale.Crop,
            )
        }
    }
}
