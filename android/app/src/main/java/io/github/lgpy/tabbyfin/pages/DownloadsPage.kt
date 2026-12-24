package io.github.lgpy.tabbyfin.pages

import io.github.lgpy.tabbyfin.ui.tv
import io.github.lgpy.tabbyfin.ui.outTo
import io.github.lgpy.tabbyfin.ui.Lead
import io.github.lgpy.tabbyfin.ui.wide
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Route
import io.github.lgpy.tabbyfin.bridge.DownloadPhase
import io.github.lgpy.tabbyfin.bridge.Downloads
import io.github.lgpy.tabbyfin.pageEnd
import io.github.lgpy.tabbyfin.pages.downloads.DownloadRowView
import io.github.lgpy.tabbyfin.pages.downloads.StorageBar
import io.github.lgpy.tabbyfin.topRoom
import io.github.lgpy.tabbyfin.ui.Confirm
import io.github.lgpy.tabbyfin.ui.Empty
import io.github.lgpy.tabbyfin.ui.Loading
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.watch

/** What's on this phone, and what's on its way. */
@Composable
fun DownloadsPage() {
    val signed = LocalSigned.current
    val navigator = LocalNavigator.current
    val play = rememberPlay()
    val run = rememberDo()
    val page = watch(signed.downloads) { downloads() }
    var removing by remember { mutableStateOf<io.github.lgpy.tabbyfin.bridge.DownloadRow?>(null) }
    val here = page
    when {
        here == null -> Loading()
        here.entries.isEmpty() -> Empty(stringResource(R.string.downloads_empty))
        else -> {
            val top = topRoom()
            val bottom = pageEnd()
            val leads = navigator.offline && !wide
            LazyColumn(
                Modifier.fillMaxSize(),
                contentPadding = PaddingValues(top = top + 8.dp, bottom = bottom, start = Side, end = Side),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                // With no connection this is Home: it opens on something to watch.
                val lead = here.entries.filter { it.phase == DownloadPhase.DONE && !it.card.watched }.map { it.card }
                // One item: a lead that comes in later would be over the top of the list.
                item(key = "header") {
                    Column(verticalArrangement = Arrangement.spacedBy(20.dp)) {
                        if (leads && lead.isNotEmpty()) {
                            Lead(lead.take(5), { it.line }, play, { navigator.open(Route.Item(it.id)) }, {}, Modifier.outTo(Side))
                        }
                        // On a phone its pill, or its tab in the dock, says its name.
                        DownloadsHeader(here, titled = wide || tv || !navigator.atRoot)
                    }
                }
                itemsIndexed(here.entries, key = { _, row -> row.id }) { index, row ->
                    val group = row.group
                    val follows = group != null && here.entries.getOrNull(index - 1)?.group == group
                    val leadsGroup = group != null && !follows && here.entries.getOrNull(index + 1)?.group == group
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        if (leadsGroup && group != null) {
                            Text(
                                group,
                                Modifier.padding(horizontal = 4.dp),
                                color = look.inkMuted,
                                style = Type.sm,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                        DownloadRowView(
                            row,
                            grouped = follows || leadsGroup,
                            online = here.online,
                            onOpen = { navigator.open(Route.Item(row.id)) },
                            onPlay = { play(row.card) },
                            onPause = { run { pauseDownload(row.id) } },
                            onResume = { run { resumeDownload(row.id) } },
                            onCancel = { run { cancelDownload(row.id) } },
                            onRetry = { run { retryDownload(row.id) } },
                            onRemove = {
                                if (row.phase == DownloadPhase.DONE) {
                                    removing = row
                                } else {
                                    run { cancelDownload(row.id) }
                                }
                            },
                        )
                    }
                }
            }
        }
    }
    removing?.let { row ->
        Confirm(
            title = stringResource(R.string.dialog_delete_title, row.title),
            words = stringResource(R.string.downloads_remove_confirm),
            action = stringResource(R.string.downloads_delete),
            onConfirm = {
                removing = null
                run { removeDownload(row.id) }
            },
            onClose = { removing = null },
            cancel = stringResource(R.string.widget_cancel),
        )
    }
}

@Composable
private fun DownloadsHeader(page: Downloads, titled: Boolean) {
    val look = look
    Column(verticalArrangement = Arrangement.spacedBy(3.dp), modifier = Modifier.fillMaxWidth()) {
        if (titled) Text(
            stringResource(R.string.downloads_title),
            Modifier.semantics { heading() },
            style = Type.title,
        )
        if (page.summary.isNotEmpty()) {
            Text(page.summary, color = look.inkMuted, style = Type.sm)
        }
        page.spaceFraction?.let { fraction ->
            StorageBar(
                fraction,
                page.takenBytes > 0uL,
                Modifier.padding(top = 8.dp).fillMaxWidth(),
            )
        }
    }
}
