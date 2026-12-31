package io.github.lgpy.tabbyfin.pages.menus

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.SubtitleSyncList
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.PlayerSheet
import io.github.lgpy.tabbyfin.ui.SheetFailed
import io.github.lgpy.tabbyfin.ui.SheetLoading
import io.github.lgpy.tabbyfin.ui.SheetMessage
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.launch

/** Where LAPSE's installation guide lives. */
private const val LAPSE_GUIDE = "https://github.com/Schwponaco-org/lapse-jellyfin-plugin#install"

/** The LAPSE subtitle sync: the subtitles it lists, one picked, and the sync run. */
@Composable
fun SubtitleSyncMenu(item: Card, preferred: String?, onClose: () -> Unit) {
    val signed = LocalSigned.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val itemId = item.id
    var list by remember(itemId) { mutableStateOf<SubtitleSyncList?>(null) }
    var problem by remember(itemId) { mutableStateOf<String?>(null) }
    var selected by remember(itemId) { mutableStateOf<Int?>(null) }
    var message by remember(itemId) { mutableStateOf<String?>(null) }
    var busy by remember(itemId) { mutableStateOf(false) }
    var attempt by remember(itemId) { mutableIntStateOf(0) }
    var wantPreferred by remember(itemId) { mutableStateOf(preferred) }

    LaunchedEffect(signed, itemId, attempt) {
        problem = null
        try {
            val loaded = signed.live.subtitleSyncTracks(itemId, wantPreferred)
            list = loaded
            selected = loaded.selected?.toInt()
            problem = null
        } catch (error: BridgeException) {
            list = null
            problem = error.words(context)
        }
    }

    val loaded = list
    val currentProblem = problem
    val currentMessage = message
    PlayerSheet(stringResource(R.string.subtitle_sync_title), onClose) {
        if (currentProblem != null) {
            item(key = "sync-problem") { SheetFailed(currentProblem, { attempt++ }) }
        } else if (loaded == null) {
            item(key = "sync-loading") { SheetLoading() }
        } else {
            item(key = "sync-item") { MenuNote(item.title) }
            if (loaded.unavailable) {
                item(key = "sync-unavailable") {
                    SheetMessage(stringResource(R.string.subtitle_sync_unavailable))
                }
                item(key = "sync-guide") { GuideLink() }
            } else if (loaded.tracks.isEmpty()) {
                item(key = "sync-empty") { SheetMessage(stringResource(R.string.subtitle_sync_none)) }
            } else {
                itemsIndexed(
                    loaded.tracks,
                    key = { index, track -> "sync-track-$index-${track.id}" },
                ) { index, track ->
                    val chosen = selected == index
                    val enabled = track.enabled && !busy
                    ListRow(
                        track.name,
                        if (enabled) {
                            {
                                selected = index
                                message = null
                            }
                        } else {
                            null
                        },
                        icon = if (chosen) Icons.CheckCircle else Icons.Subtitles,
                        line = track.detail,
                        chosen = chosen,
                        enabled = enabled,
                    )
                }
                if (busy) {
                    item(key = "sync-busy") { SheetMessage(stringResource(R.string.subtitle_sync_working)) }
                }
                item(key = "sync-submit") {
                    Button(
                        stringResource(R.string.subtitle_sync_submit),
                        {
                            val index = selected
                            val track = index?.let { loaded.tracks.getOrNull(it) }
                            if (track != null && track.enabled && !busy) {
                                busy = true
                                message = null
                                scope.launch {
                                    try {
                                        val done = signed.live.syncSubtitle(itemId, track.id)
                                        if (done.closed) {
                                            busy = false
                                            onClose()
                                        } else {
                                            message = done.message
                                            if (done.refresh) {
                                                wantPreferred = track.id
                                                selected = null
                                                attempt++
                                            }
                                            busy = false
                                        }
                                    } catch (error: BridgeException) {
                                        busy = false
                                        message = error.words(context)
                                    }
                                }
                            }
                        },
                        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                        enabled = selected != null && !busy,
                    )
                }
            }
            if (currentMessage != null) {
                item(key = "sync-message") { MenuNote(currentMessage) }
            }
        }
    }
}

@Composable
private fun GuideLink() {
    val look = look
    val links = LocalUriHandler.current
    Text(
        stringResource(R.string.subtitle_sync_setup_guide),
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp)
            .heightIn(min = 48.dp)
            .focusRing(Shapes.control)
            .clip(Shapes.control)
            .clickable(role = Role.Button) { links.openUri(LAPSE_GUIDE) }
            .padding(horizontal = 16.dp, vertical = 12.dp),
        color = look.brand,
        style = Type.sm,
        fontWeight = FontWeight.SemiBold,
        textAlign = TextAlign.Center,
    )
}
