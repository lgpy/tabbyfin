package io.github.lgpy.tabbyfin.pages

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.QueueSnapshot
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Field
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.Sheet
import io.github.lgpy.tabbyfin.ui.Spinner
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.launch

/** Saving what's playing and what's queued as a playlist, with the show's or item's name. */
@Composable
fun SaveQueueSheet(onClose: () -> Unit) {
    val signed = LocalSigned.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val look = look
    var snapshot by remember { mutableStateOf<QueueSnapshot?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var loadKey by remember { mutableIntStateOf(0) }
    var typed by rememberSaveable { mutableStateOf("") }
    var seeded by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    val focusRequester = remember { FocusRequester() }

    LaunchedEffect(loadKey) {
        problem = null
        try {
            val found = signed.live.queueSnapshot()
            snapshot = found
            if (found == null) {
                onClose()
            } else if (!seeded) {
                typed = found.name
                seeded = true
            }
        } catch (error: BridgeException) {
            problem = error.words(context)
        }
    }
    LaunchedEffect(snapshot) {
        if (snapshot != null) focusRequester.requestFocus()
    }

    fun save() {
        val current = snapshot ?: return
        val name = typed.trim()
        if (busy || name.isEmpty()) return
        busy = true
        scope.launch {
            try {
                signed.live.saveQueue(name, current.ids)
                busy = false
                onClose()
            } catch (error: BridgeException) {
                busy = false
                signed.say(error.words(context))
            }
        }
    }

    Sheet(stringResource(R.string.dialog_save_queue), onClose) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            val current = snapshot
            when {
                current != null -> {
                    Text(current.subtitle, color = look.inkMuted, style = Type.sm)
                    Field(
                        typed,
                        { typed = it },
                        stringResource(R.string.dialog_name),
                        enabled = !busy,
                        action = ImeAction.Done,
                        onAction = { save() },
                        focusRequester = focusRequester,
                    )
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
                problem != null -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(problem ?: "", color = look.inkMuted, style = Type.sm)
                    Button(stringResource(R.string.widget_retry), {
                        problem = null
                        loadKey++
                    }, kind = Kind.Quiet)
                }
                else -> Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) {
                    Spinner()
                }
            }
        }
    }
}
