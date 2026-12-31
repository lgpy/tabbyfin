package io.github.lgpy.tabbyfin.pages.downloads

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.CardKind
import io.github.lgpy.tabbyfin.bridge.DownloadEpisode
import io.github.lgpy.tabbyfin.bridge.DownloadOffer
import io.github.lgpy.tabbyfin.bridge.DownloadOptions
import io.github.lgpy.tabbyfin.bridge.DownloadPhase
import io.github.lgpy.tabbyfin.bridge.LiveSession
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look

@Composable
fun DownloadOptionsView(
    options: DownloadOptions,
    busy: Boolean,
    onAction: (suspend LiveSession.() -> Unit) -> Unit,
    /** The same, for what puts a download on its way. */
    onStart: (suspend LiveSession.() -> Unit) -> Unit,
    onRemove: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val look = look
    val isShow = options.kind == CardKind.SERIES || options.kind == CardKind.SEASON
    var selected by remember(options.itemId) { mutableStateOf(options.versions.firstOrNull()?.id) }
    val chosen = selected?.takeIf { id -> options.versions.any { it.id == id } }
        ?: options.versions.firstOrNull()?.id
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (options.detail.isNotEmpty()) {
            Text(
                options.detail,
                Modifier.padding(horizontal = 16.dp),
                color = look.inkMuted,
                style = Type.sm,
            )
        }
        if (options.status.isNotEmpty()) {
            Text(
                options.status,
                Modifier.padding(horizontal = 16.dp),
                color = if (options.phase == DownloadPhase.FAILED) look.danger else look.inkMuted,
                style = Type.sm,
            )
        }
        options.message?.let { message ->
            Text(
                message,
                Modifier.padding(horizontal = 16.dp),
                color = look.danger,
                style = Type.sm,
            )
        }
        if (options.note.isNotEmpty()) {
            Text(
                options.note,
                Modifier.padding(horizontal = 16.dp),
                color = look.inkMuted,
                style = Type.sm,
            )
        }
        if (options.versions.size > 1 && options.offer == DownloadOffer.DOWNLOAD && options.phase == null) {
            Text(
                stringResource(R.string.item_version),
                Modifier.padding(horizontal = 16.dp),
                color = look.inkMuted,
                style = Type.sm,
                fontWeight = FontWeight.SemiBold,
            )
            for (version in options.versions) {
                ListRow(
                    version.name,
                    { selected = version.id },
                    line = version.detail,
                    icon = Icons.Layers,
                    chosen = version.id == chosen,
                    enabled = !busy,
                )
            }
        }
        if (options.seasons.isNotEmpty()) {
            LazyColumn(
                Modifier.fillMaxWidth().heightIn(max = 360.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                options.seasons.forEachIndexed { index, season ->
                    if (season.title.isNotEmpty()) {
                        item(key = "season-heading-${season.title}-$index") {
                            Text(
                                season.title,
                                Modifier.padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 4.dp),
                                color = look.inkMuted,
                                style = Type.sm,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }
                    items(season.episodes, key = { it.id }) { episode ->
                        DownloadEpisodeRow(episode)
                    }
                }
            }
        }
        if (options.seasons.isEmpty() && options.versions.isEmpty() && options.offer == null) {
            Text(
                stringResource(
                    if (isShow) R.string.item_no_episodes else R.string.downloads_error_not_downloadable,
                ),
                Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                color = look.inkMuted,
                style = Type.base,
            )
        }
        when (options.offer) {
            DownloadOffer.DOWNLOAD -> Button(
                stringResource(if (isShow) R.string.item_download_all_episodes else R.string.item_download),
                {
                    onStart {
                        download(options.itemId, if (isShow) null else chosen)
                    }
                },
                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                icon = Icons.Download,
                enabled = !busy && options.canDownload && (isShow || chosen != null),
                busy = busy,
            )
            DownloadOffer.REMOVE -> Button(
                stringResource(R.string.item_remove_download),
                onRemove,
                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                icon = Icons.DeleteOutline,
                kind = Kind.Danger,
                enabled = !busy,
                busy = busy,
            )
            DownloadOffer.RETRY -> Button(
                stringResource(R.string.item_retry_download),
                { onStart { retryDownload(options.itemId) } },
                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                icon = Icons.Refresh,
                enabled = !busy,
                busy = busy,
            )
            DownloadOffer.CANCEL -> Button(
                stringResource(R.string.downloads_action_cancel),
                { onAction { cancelDownload(options.itemId) } },
                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                icon = Icons.Close,
                kind = Kind.Quiet,
                enabled = !busy,
                busy = busy,
            )
            null -> Unit
        }
    }
}

@Composable
private fun DownloadEpisodeRow(episode: DownloadEpisode) {
    val detail = listOfNotNull(
        episode.label.takeIf { it.isNotEmpty() },
        episode.status.takeIf { it.isNotEmpty() },
        episode.message,
    ).joinToString(" · ")
    val icon = when (episode.phase) {
        DownloadPhase.DONE -> Icons.CheckCircle
        DownloadPhase.FAILED -> Icons.ErrorOutline
        DownloadPhase.PAUSED -> Icons.Pause
        DownloadPhase.QUEUED, DownloadPhase.DOWNLOADING -> Icons.Downloading
        null -> Icons.Download
    }
    ListRow(
        episode.title,
        onClick = null,
        icon = icon,
        line = detail,
        enabled = episode.canDownload || episode.phase != null,
    )
}
