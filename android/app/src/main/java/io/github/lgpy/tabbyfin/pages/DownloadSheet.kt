package io.github.lgpy.tabbyfin.pages

import io.github.lgpy.tabbyfin.ui.Type
import androidx.compose.material3.Text
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.CardKind
import io.github.lgpy.tabbyfin.bridge.DownloadOptions
import io.github.lgpy.tabbyfin.bridge.LiveSession
import io.github.lgpy.tabbyfin.pages.downloads.DownloadOptionsView
import io.github.lgpy.tabbyfin.ui.Confirm
import io.github.lgpy.tabbyfin.ui.Failed
import io.github.lgpy.tabbyfin.ui.Sheet
import io.github.lgpy.tabbyfin.ui.Spinner
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.launch

/** Downloading [card]: the choices there are, then the download. */
@Composable
fun DownloadSheet(card: Card, onClose: () -> Unit) {
    val signed = LocalSigned.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var options by remember(card.id) { mutableStateOf<DownloadOptions?>(null) }
    var problem by remember(card.id) { mutableStateOf<String?>(null) }
    var attempt by remember(card.id) { mutableIntStateOf(0) }
    var busy by remember(card.id) { mutableStateOf(false) }
    var confirming by remember(card.id) { mutableStateOf(false) }
    LaunchedEffect(card.id, attempt) {
        try {
            options = signed.live.downloadSheet(card.id)
            problem = null
        } catch (failure: BridgeException) {
            problem = failure.words(context)
        }
    }
    val underWay = stringResource(R.string.downloads_activity_downloading)
    val downloads = stringResource(R.string.shell_downloads)
    fun act(work: suspend LiveSession.() -> Unit, close: Boolean = true, starts: Boolean = false) {
        if (busy) return
        busy = true
        scope.launch {
            try {
                work(signed.live)
                if (starts) signed.downloading(card.title, underWay, downloads)
                if (close) onClose()
            } catch (failure: BridgeException) {
                signed.say(failure.words(context))
            } finally {
                busy = false
            }
        }
    }
    Sheet(card.title, onClose) {
        if (card.kind == CardKind.EPISODE && card.line.isNotEmpty()) {
            Text(card.line, Modifier.padding(start = 16.dp, end = 16.dp, bottom = 8.dp), style = Type.base)
        }
        val loaded = options
        when {
            loaded != null -> DownloadOptionsView(
                loaded,
                busy,
                onAction = { work -> act(work) },
                onStart = { work -> act(work, starts = true) },
                onRemove = { confirming = true },
            )
            problem != null -> Failed(
                problem.orEmpty(),
                { attempt++ },
                Modifier.fillMaxWidth().heightIn(min = 200.dp),
            )
            else -> Box(
                Modifier.fillMaxWidth().heightIn(min = 160.dp),
                contentAlignment = Alignment.Center,
            ) { Spinner() }
        }
    }
    val loaded = options
    if (confirming && loaded != null) {
        val isShow = loaded.kind == CardKind.SERIES || loaded.kind == CardKind.SEASON
        Confirm(
            title = stringResource(R.string.dialog_delete_title, card.title),
            words = stringResource(
                if (isShow) R.string.downloads_remove_all_confirm else R.string.downloads_remove_confirm,
            ),
            action = stringResource(R.string.downloads_delete),
            onConfirm = {
                confirming = false
                act({ removeDownload(loaded.itemId) })
            },
            onClose = { confirming = false },
            cancel = stringResource(R.string.widget_cancel),
        )
    }
}
