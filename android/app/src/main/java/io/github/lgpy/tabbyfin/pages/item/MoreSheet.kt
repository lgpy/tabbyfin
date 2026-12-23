package io.github.lgpy.tabbyfin.pages.item

import kotlin.math.roundToInt
import io.github.lgpy.tabbyfin.bridge.DownloadPhase
import io.github.lgpy.tabbyfin.watch
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.ui.tv
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.ItemPage as ItemPageData
import io.github.lgpy.tabbyfin.bridge.Source
import io.github.lgpy.tabbyfin.ui.Hairline
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.Sheet
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look

/**
 * Everything the page doesn't show as a button, in the sheet's groups: playing it and the tracks
 * it plays with, keeping track of it, the file, then its versions. A callback left out (a sheet another page owns)
 * leaves its row out too.
 */
@Composable
fun MoreSheet(
    page: ItemPageData,
    source: Source?,
    selectedIndex: Int,
    audio: Int?,
    subtitle: Int?,
    onPick: (TrackPicker) -> Unit,
    onClose: () -> Unit,
    onFromStart: () -> Unit,
    onShuffle: () -> Unit,
    onTrailer: () -> Unit,
    onTogglePlayed: () -> Unit,
    onToggleFavorite: () -> Unit,
    onAddToPlaylist: () -> Unit,
    onDownload: () -> Unit,
    onMediaInfo: () -> Unit,
    onVersion: (Int) -> Unit,
    onEditPlaylist: (() -> Unit)? = null,
    onDeletePlaylist: (() -> Unit)? = null,
    onSearchSubtitles: (() -> Unit)? = null,
    onSyncSubtitles: (() -> Unit)? = null,
) {
    val look = look
    val card = page.card
    val actions = page.actions
    val detail = source?.sheetDetail ?: page.sheetDetail
    fun pick(does: () -> Unit): () -> Unit = {
        onClose()
        does()
    }
    Sheet(page.name, onClose) {
        if (detail.isNotEmpty()) {
            Text(
                detail,
                Modifier.padding(horizontal = 16.dp).padding(bottom = 8.dp),
                color = look.inkMuted,
                style = Type.sm,
            )
        }
        var started = false
        val play = actions.fromStart || actions.shuffle || actions.trailer
        if (play) {
            if (actions.fromStart) {
                ListRow(stringResource(R.string.item_from_start), pick(onFromStart), icon = Icons.Replay)
            }
            if (actions.shuffle) {
                ListRow(stringResource(R.string.item_shuffle), pick(onShuffle), icon = Icons.Shuffle)
            }
            if (actions.trailer) {
                ListRow(
                    stringResource(R.string.item_trailer),
                    pick(onTrailer),
                    icon = if (page.localTrailer != null) Icons.Movie else Icons.OpenInNew,
                )
            }
            started = true
        }
        if (source != null && (source.audio.isNotEmpty() || source.subtitles.isNotEmpty())) {
            if (source.audio.isNotEmpty()) {
                ListRow(
                    stringResource(R.string.player_audio),
                    pick { onPick(TrackPicker.AUDIO) },
                    icon = Icons.Audiotrack,
                    value = source.audioLabel(audio),
                    leads = true,
                )
            }
            if (source.subtitles.isNotEmpty()) {
                ListRow(
                    stringResource(R.string.player_subtitles),
                    pick { onPick(TrackPicker.SUBTITLES) },
                    icon = Icons.Subtitles,
                    value = source.subtitleLabel(subtitle),
                    leads = true,
                )
            }
            started = true
        }
        val edit = actions.editPlaylist && onEditPlaylist != null
        val delete = actions.deletePlaylist && onDeletePlaylist != null
        val track = actions.togglePlayed || actions.toggleFavorite || actions.addToPlaylist || edit || delete
        if (track) {
            if (started) Hairline(Modifier.padding(vertical = 8.dp))
            if (actions.togglePlayed) {
                val watched = card.watched
                ListRow(
                    stringResource(if (watched) R.string.item_sheet_mark_unwatched else R.string.item_sheet_mark_watched),
                    pick(onTogglePlayed),
                    icon = if (watched) Icons.CheckCircle else Icons.CheckCircleOutline,
                )
            }
            if (actions.toggleFavorite) {
                val favorite = card.favorite
                ListRow(
                    stringResource(if (favorite) R.string.item_sheet_remove_favorite else R.string.item_sheet_add_favorite),
                    pick(onToggleFavorite),
                    icon = if (favorite) Icons.Favorite else Icons.FavoriteOutline,
                )
            }
            if (actions.addToPlaylist) {
                ListRow(
                    stringResource(R.string.item_sheet_add_to_playlist),
                    pick(onAddToPlaylist),
                    icon = Icons.PlaylistAdd,
                )
            }
            if (edit && onEditPlaylist != null) {
                ListRow(stringResource(R.string.item_sheet_edit_playlist), pick(onEditPlaylist), icon = Icons.Edit)
            }
            if (delete && onDeletePlaylist != null) {
                ListRow(
                    stringResource(R.string.item_sheet_delete_playlist),
                    pick(onDeletePlaylist),
                    icon = Icons.Delete,
                    danger = true,
                )
            }
            started = true
        }
        val search = actions.searchSubtitles && onSearchSubtitles != null
        val sync = actions.syncSubtitles && onSyncSubtitles != null
        val file = (actions.download && !tv) || search || sync || actions.mediaInfo
        if (file) {
            if (started) Hairline(Modifier.padding(vertical = 8.dp))
            if (actions.download && !tv) {
                val signed = LocalSigned.current
                val info = watch(signed.downloads) { downloadInfo(card.id) }
                val percent = info?.fraction?.let { stringResource(R.string.downloads_percent, (it * 100).roundToInt().toString()) }
                ListRow(
                    info?.label ?: stringResource(R.string.item_download),
                    pick(onDownload),
                    icon = when (info?.phase) {
                        DownloadPhase.DOWNLOADING, DownloadPhase.QUEUED, DownloadPhase.PAUSED -> Icons.Downloading
                        DownloadPhase.DONE -> Icons.DownloadDone
                        else -> Icons.Download
                    },
                    value = percent ?: source?.sizeText,
                )
            }
            if (search && onSearchSubtitles != null) {
                ListRow(
                    stringResource(R.string.item_sheet_search_subtitles),
                    pick(onSearchSubtitles),
                    icon = Icons.Subtitles,
                )
            }
            if (sync && onSyncSubtitles != null) {
                ListRow(
                    stringResource(R.string.item_sheet_sync_subtitles),
                    pick(onSyncSubtitles),
                    icon = Icons.Sync,
                )
            }
            if (actions.mediaInfo) {
                ListRow(stringResource(R.string.item_media_info), pick(onMediaInfo), icon = Icons.Info)
            }
            started = true
        }
        if (actions.versions && page.sources.size > 1) {
            if (started) Hairline(Modifier.padding(vertical = 8.dp))
            page.sources.forEachIndexed { index, choice ->
                ListRow(
                    choice.name,
                    pick { onVersion(index) },
                    icon = Icons.Layers,
                    chosen = index == selectedIndex,
                )
            }
        }
    }
}