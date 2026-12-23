package io.github.lgpy.tabbyfin.pages

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.Sheet
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.launch

/** Confirming the deletion of a playlist, then going back from its page. */
@Composable
fun DeletePlaylistSheet(card: Card, onClose: () -> Unit) {
    val signed = LocalSigned.current
    val navigator = LocalNavigator.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val look = look
    var busy by remember { mutableStateOf(false) }

    fun remove() {
        if (busy) return
        busy = true
        scope.launch {
            try {
                signed.live.deletePlaylist(card.id, card.title)
                busy = false
                onClose()
                navigator.back()
            } catch (error: BridgeException) {
                busy = false
                signed.say(error.words(context))
            }
        }
    }

    Sheet(stringResource(R.string.dialog_delete_title, card.title), onClose) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(stringResource(R.string.dialog_delete_note), color = look.ink, style = Type.base)
            Row(
                Modifier.fillMaxWidth(),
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
                    stringResource(R.string.dialog_delete),
                    { remove() },
                    Modifier.weight(1f),
                    kind = Kind.Danger,
                    busy = busy,
                )
            }
        }
    }
}
