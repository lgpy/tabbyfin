package io.github.lgpy.tabbyfin.pages.account

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import io.github.lgpy.tabbyfin.Accounts
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Signed
import io.github.lgpy.tabbyfin.bridge.AuthoriseOutcome
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Field
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Themed
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.holdsFocus
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Authorise another device's Quick Connect code as the signed-in user. */
@Composable
fun AuthoriseDevice(signed: Signed, accounts: Accounts, onDone: () -> Unit, onClose: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var typed by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    fun authorise() {
        val code = typed.trim()
        if (busy || code.isEmpty()) return
        busy = true
        error = null
        scope.launch {
            try {
                when (val outcome = accounts.authorizeDevice(signed, code)) {
                    AuthoriseOutcome.Done -> {
                        busy = false
                        onDone()
                    }
                    AuthoriseOutcome.Off -> {
                        error = context.getString(R.string.dialog_authorise_off)
                        busy = false
                    }
                    is AuthoriseOutcome.Failed -> {
                        error = when (outcome.error.code) {
                            "not-found" -> context.getString(R.string.dialog_authorise_wrong)
                            "status" -> context.getString(R.string.dialog_authorise_failed)
                            else -> outcome.error.words(context)
                        }
                        busy = false
                    }
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (problem: BridgeException) {
                error = problem.words(context)
                busy = false
            }
        }
    }

    Dialog(onDismissRequest = onClose) {
        Themed(look) {
            Column(
                Modifier
                    .widthIn(max = 440.dp)
                    .fillMaxWidth()
                    .clip(Shapes.panel)
                    .background(look.surface)
                    .holdsFocus()
                    .padding(24.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(
                    stringResource(R.string.dialog_authorise_title),
                    color = look.ink,
                    style = Type.lg,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    stringResource(R.string.dialog_authorise_note, signed.info.username),
                    color = look.inkMuted,
                    style = Type.sm,
                )
                Field(
                    typed,
                    { typed = it },
                    stringResource(R.string.dialog_authorise_code),
                    enabled = !busy,
                    keyboard = KeyboardType.Text,
                    action = ImeAction.Go,
                    onAction = { authorise() },
                )
                error?.let { message ->
                    Text(
                        message,
                        color = look.inkMuted,
                        style = Type.sm,
                        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                    )
                }
                Row(
                    Modifier.fillMaxWidth().padding(top = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Button(
                        stringResource(R.string.dialog_authorise),
                        { authorise() },
                        Modifier.weight(1f),
                        busy = busy,
                        enabled = !busy && typed.isNotBlank(),
                    )
                    Button(
                        stringResource(R.string.widget_cancel),
                        onClose,
                        Modifier.weight(1f),
                        kind = Kind.Quiet,
                    )
                }
            }
        }
    }
}
