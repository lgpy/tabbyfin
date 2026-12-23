package io.github.lgpy.tabbyfin.pages

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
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
import io.github.lgpy.tabbyfin.bridge.Playlist
import io.github.lgpy.tabbyfin.bridge.PlaylistChoice
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Field
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.Sheet
import io.github.lgpy.tabbyfin.ui.Spinner
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.launch

/** Adding [card] to a playlist, or to a new one. */
@Composable
fun PlaylistSheet(card: Card, onClose: () -> Unit) {
    val signed = LocalSigned.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val look = look
    var typed by rememberSaveable { mutableStateOf("") }
    var playlists by remember { mutableStateOf<List<Playlist>?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var loadKey by remember { mutableIntStateOf(0) }
    var busy by remember { mutableStateOf(false) }
    val focusRequester = remember { FocusRequester() }
    val choices = remember(playlists, typed) {
        playlists?.let { signed.live.playlistChoices(it, typed) } ?: emptyList()
    }

    LaunchedEffect(loadKey) {
        problem = null
        playlists = null
        try {
            playlists = signed.live.playlists()
        } catch (error: BridgeException) {
            problem = error.words(context)
        }
    }
    LaunchedEffect(Unit) { focusRequester.requestFocus() }

    fun choose(choice: PlaylistChoice) {
        if (busy) return
        busy = true
        scope.launch {
            try {
                signed.live.addToPlaylist(card.id, choice.playlistId, choice.name)
                busy = false
                onClose()
            } catch (error: BridgeException) {
                busy = false
                signed.say(error.words(context))
            }
        }
    }

    Sheet(stringResource(R.string.dialog_add_to_playlist), onClose) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                stringResource(R.string.dialog_add_subtitle),
                color = look.inkMuted,
                style = Type.sm,
            )
            Field(
                typed,
                { typed = it },
                stringResource(R.string.dialog_name),
                showLabel = false,
                hint = stringResource(R.string.dialog_name),
                enabled = !busy,
                action = ImeAction.Done,
                onAction = { choices.firstOrNull()?.let { choose(it) } },
                focusRequester = focusRequester,
            )
            if (busy) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Start) {
                    Spinner(20.dp)
                }
            }
            when {
                playlists == null && problem == null -> Text(
                    stringResource(R.string.dialog_loading_playlists),
                    color = look.inkMuted,
                    style = Type.sm,
                )
                playlists == null && problem != null -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(problem ?: "", color = look.inkMuted, style = Type.sm)
                    Button(stringResource(R.string.widget_retry), {
                        problem = null
                        playlists = null
                        loadKey++
                    }, kind = Kind.Quiet)
                }
                choices.isEmpty() -> Text(
                    stringResource(
                        if (typed.trim().isEmpty()) R.string.dialog_no_playlists
                        else R.string.dialog_no_playlist_named,
                    ),
                    color = look.inkMuted,
                    style = Type.sm,
                )
                else -> Column(
                    Modifier.fillMaxWidth().heightIn(max = 320.dp).verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    for (choice in choices) {
                        ListRow(
                            choice.title,
                            { choose(choice) },
                            icon = if (choice.isNew) Icons.Add else Icons.PlaylistPlay,
                            value = choice.detail,
                            enabled = !busy,
                        )
                    }
                }
            }
        }
    }
}
