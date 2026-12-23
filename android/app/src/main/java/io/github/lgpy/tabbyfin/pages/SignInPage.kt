package io.github.lgpy.tabbyfin.pages

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.Accounts
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Standing
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.ServerInfo
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Face
import io.github.lgpy.tabbyfin.ui.Field
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.Mascot
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.launch

/** Finding a server, then signing in on it. */
@Composable
fun SignInPage(accounts: Accounts, from: Standing.SignedOut) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var address by rememberSaveable { mutableStateOf(from.account?.url.orEmpty()) }
    var username by rememberSaveable { mutableStateOf(from.account?.username.orEmpty()) }
    // Never saved: it would be in the phone's storage.
    var password by remember { mutableStateOf("") }
    var server by remember { mutableStateOf<ServerInfo?>(null) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember(from) { mutableStateOf(from.problem) }

    fun attempt(does: suspend () -> Unit) {
        if (busy) return
        busy = true
        problem = null
        scope.launch {
            try {
                does()
            } catch (refused: BridgeException) {
                problem = refused.words(context)
            } finally {
                busy = false
            }
        }
    }
    val connect = { attempt { server = accounts.find(address) } }
    val signIn = { server?.let { attempt { accounts.signIn(it, username, password) } } ?: Unit }

    Column(
        Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .windowInsetsPadding(WindowInsets.safeDrawing)
            .padding(24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
    ) {
        val found = server
        Box(contentAlignment = Alignment.Center) {
            Box(Modifier.size(260.dp).background(Brush.radialGradient(listOf(look.glow, Color.Transparent))))
            Mascot(if (problem != null) Face.Confused else Face.Cute, size = 128.dp)
        }
        Text(
            found?.let { stringResource(R.string.login_to_server, it.serverName ?: it.url) } ?: stringResource(R.string.login_welcome),
            style = Type.xxl,
            fontWeight = FontWeight.SemiBold,
            textAlign = TextAlign.Center,
        )
        Text(
            found?.let { stringResource(R.string.login_server_line, it.version.orEmpty(), it.url) }
                ?: stringResource(R.string.login_welcome_subtitle),
            color = look.inkMuted,
            style = Type.sm,
            textAlign = TextAlign.Center,
        )
        Column(Modifier.widthIn(max = 420.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            if (found == null) {
                Field(
                    address,
                    { address = it },
                    stringResource(R.string.login_server_address),
                    hint = stringResource(R.string.login_address_hint),
                    keyboard = KeyboardType.Uri,
                    action = ImeAction.Go,
                    onAction = connect,
                )
                Problem(problem)
                Button(stringResource(R.string.login_connect), connect, Modifier.fillMaxWidth(), busy = busy, enabled = address.isNotBlank())
            } else {
                Field(username, { username = it }, stringResource(R.string.login_username))
                Field(
                    password,
                    { password = it },
                    stringResource(R.string.login_password),
                    password = true,
                    action = ImeAction.Go,
                    onAction = signIn,
                )
                Problem(problem)
                Button(stringResource(R.string.login_sign_in), signIn, Modifier.fillMaxWidth(), busy = busy, enabled = username.isNotBlank())
                Button(
                    stringResource(R.string.login_use_another_server),
                    {
                        server = null
                        problem = null
                    },
                    Modifier.fillMaxWidth(),
                    kind = Kind.Quiet,
                )
            }
        }
    }
}

@Composable
private fun Problem(words: String?) {
    if (words != null) {
        Text(words, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, color = look.danger, style = Type.sm)
    }
}
