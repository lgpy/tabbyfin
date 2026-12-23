package io.github.lgpy.tabbyfin.pages

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Field
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.Sheet
import io.github.lgpy.tabbyfin.ui.SwitchRow
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.launch

/**
 * Editing a playlist: renaming it, and sharing it with everyone on the server. Saves only what
 * changed, and leaves sharing as it is if it couldn't be read.
 */
@Composable
fun RenamePlaylistSheet(card: Card, onClose: () -> Unit) {
    val signed = LocalSigned.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val look = look
    var typed by rememberSaveable(card.id) { mutableStateOf(card.title) }
    var shared by remember(card.id) { mutableStateOf<Boolean?>(null) }
    var publicProblem by remember(card.id) { mutableStateOf<String?>(null) }
    var publicKey by remember(card.id) { mutableIntStateOf(0) }
    var busy by remember { mutableStateOf(false) }
    val focusRequester = remember { FocusRequester() }

    LaunchedEffect(publicKey) {
        publicProblem = null
        shared = null
        try {
            shared = signed.live.playlistPublic(card.id)
        } catch (error: BridgeException) {
            publicProblem = error.words(context)
        }
    }
    LaunchedEffect(Unit) { focusRequester.requestFocus() }

    fun save() {
        if (busy) return
        val name = typed.trim()
        if (name.isEmpty()) return
        busy = true
        val changed = name.takeIf { it != card.title }
        val visibility = shared
        scope.launch {
            try {
                signed.live.editPlaylist(card.id, changed, visibility)
                busy = false
                onClose()
            } catch (error: BridgeException) {
                busy = false
                signed.say(error.words(context))
            }
        }
    }

    Sheet(stringResource(R.string.dialog_edit_playlist), onClose) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Field(
                typed,
                { typed = it },
                stringResource(R.string.dialog_name),
                enabled = !busy,
                action = ImeAction.Done,
                onAction = { save() },
                focusRequester = focusRequester,
            )
            val public = shared
            when {
                public != null -> SwitchRow(
                    stringResource(R.string.dialog_sharing),
                    public,
                    { shared = it },
                    enabled = !busy,
                )
                publicProblem != null -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(publicProblem ?: "", color = look.inkMuted, style = Type.sm)
                    Button(stringResource(R.string.widget_retry), {
                        publicProblem = null
                        shared = null
                        publicKey++
                    }, kind = Kind.Quiet)
                }
                else -> Text(
                    stringResource(R.string.dialog_checking_sharing),
                    color = look.inkMuted,
                    style = Type.sm,
                )
            }
            Row(
                Modifier.fillMaxWidth().padding(top = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Button(
                    stringResource(R.string.widget_cancel),
                    onClose,
                    Modifier.weight(1f),
                    kind = Kind.Quiet,
                    enabled = !busy,
                )
                Button(
                    stringResource(R.string.dialog_save),
                    { save() },
                    Modifier.weight(1f),
                    busy = busy,
                    enabled = typed.trim().isNotEmpty(),
                )
            }
        }
    }
}
