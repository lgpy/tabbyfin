package io.github.lgpy.tabbyfin.pages

import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.imePadding
import io.github.lgpy.tabbyfin.ui.tv
import io.github.lgpy.tabbyfin.ui.holdsFocus
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.platform.LocalAutofillManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.lgpy.tabbyfin.Accounts
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Standing
import io.github.lgpy.tabbyfin.bridge.AccountListener
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.DiscoveredServerInfo
import io.github.lgpy.tabbyfin.bridge.SavedAccount
import io.github.lgpy.tabbyfin.bridge.ServerInfo
import io.github.lgpy.tabbyfin.bridge.minSupportedVersion
import io.github.lgpy.tabbyfin.pages.account.AccountRow
import io.github.lgpy.tabbyfin.pages.account.DiscoveredRow
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.CodeBlock
import io.github.lgpy.tabbyfin.ui.Confirm
import io.github.lgpy.tabbyfin.ui.Face
import io.github.lgpy.tabbyfin.ui.Field
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.Mascot
import io.github.lgpy.tabbyfin.ui.Notice
import io.github.lgpy.tabbyfin.ui.NoticeTone
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.Waiting
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** What the sign-in form is waiting on. */
private enum class Busy { Connecting, SigningIn, QuickConnect }

/** Finding a server, then signing in on it; saved accounts first, to carry on with. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SignInPage(accounts: Accounts, from: Standing.SignedOut) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val focus = LocalFocusManager.current
    val autofill = LocalAutofillManager.current
    val saved by accounts.saved.collectAsStateWithLifecycle()
    val prefill = from.account

    var address by rememberSaveable(prefill?.accountKey, prefill?.url) { mutableStateOf(prefill?.url.orEmpty()) }
    var username by rememberSaveable(prefill?.accountKey, prefill?.username) {
        mutableStateOf(prefill?.username.orEmpty())
    }
    // Never saved: it would be in the phone's storage.
    var password by remember(prefill?.accountKey, prefill?.url) { mutableStateOf("") }
    var server by remember { mutableStateOf<ServerInfo?>(null) }
    var unencrypted by remember { mutableStateOf<ServerInfo?>(null) }
    var quickCode by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf<Busy?>(null) }
    var status by remember { mutableStateOf<String?>(null) }
    var problem by remember(from.problem, prefill?.accountKey) { mutableStateOf(from.problem) }
    var discovered by remember { mutableStateOf<List<DiscoveredServerInfo>>(emptyList()) }
    var discoverRound by remember { mutableIntStateOf(if (prefill?.url.isNullOrBlank()) 0 else -1) }
    var forgetting by remember { mutableStateOf<SavedAccount?>(null) }
    val job = remember { arrayOfNulls<Job>(1) }
    val generation = remember { intArrayOf(0) }

    fun cancelActive() {
        job[0]?.cancel()
        job[0] = null
        generation[0]++
        busy = null
        status = null
        quickCode = null
    }

    fun changeServer() {
        cancelActive()
        server = null
        unencrypted = null
        problem = null
        password = ""
        discoverRound++
    }

    fun startConnect(clearError: Boolean) {
        if (busy != null) return
        val input = address.trim()
        if (input.isEmpty()) {
            problem = context.getString(R.string.login_address_required)
            return
        }
        cancelActive()
        if (clearError) problem = null
        val token = ++generation[0]
        busy = Busy.Connecting
        val listener = object : AccountListener {
            override fun onServerStarting() {
                if (generation[0] == token) {
                    scope.launch {
                        if (generation[0] == token && busy == Busy.Connecting) {
                            status = context.getString(R.string.login_server_starting)
                        }
                    }
                }
            }

            override fun onQuickConnectCode(code: String) = Unit
        }
        job[0] = scope.launch {
            try {
                val found = accounts.probe(input, listener)
                if (generation[0] != token) return@launch
                job[0] = null
                busy = null
                status = null
                if (found.unencrypted) {
                    unencrypted = found
                } else {
                    server = found
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (refused: BridgeException) {
                if (generation[0] != token) return@launch
                job[0] = null
                busy = null
                status = null
                problem = refused.words(context)
            }
        }
    }

    fun connectAnyway() {
        val found = unencrypted ?: return
        unencrypted = null
        server = found
    }

    fun startSignIn() {
        if (busy != null) return
        val found = server ?: return
        val name = username.trim()
        if (name.isEmpty()) {
            problem = context.getString(R.string.login_username_required)
            return
        }
        val pass = password
        cancelActive()
        problem = null
        val token = ++generation[0]
        busy = Busy.SigningIn
        val listener = object : AccountListener {
            override fun onServerStarting() = Unit

            override fun onQuickConnectCode(code: String) = Unit
        }
        job[0] = scope.launch {
            try {
                accounts.signIn(found, name, pass)
                // It was right: a password manager offers to keep it.
                autofill?.commit()
                password = ""
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (refused: BridgeException) {
                if (generation[0] != token) return@launch
                job[0] = null
                busy = null
                problem = refused.words(context)
            }
        }
    }

    fun startQuickConnect() {
        if (busy != null) return
        val found = server ?: return
        cancelActive()
        problem = null
        val token = ++generation[0]
        busy = Busy.QuickConnect
        val listener = object : AccountListener {
            override fun onServerStarting() = Unit

            override fun onQuickConnectCode(code: String) {
                if (generation[0] == token) {
                    scope.launch {
                        if (generation[0] == token && busy == Busy.QuickConnect) quickCode = code
                    }
                }
            }
        }
        job[0] = scope.launch {
            try {
                accounts.signInWithQuickConnect(found, listener)
                password = ""
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (refused: BridgeException) {
                if (generation[0] != token) return@launch
                job[0] = null
                quickCode = null
                busy = null
                problem = refused.words(context)
            }
        }
    }

    fun cancelQuickConnect() {
        cancelActive()
        job[0] = null
        busy = null
        quickCode = null
        status = null
    }

    LaunchedEffect(prefill?.accountKey, prefill?.url) {
        if (!prefill?.url.isNullOrBlank() && server == null && unencrypted == null && busy == null) {
            startConnect(clearError = false)
        }
    }
    val onTv = tv
    // Nobody wants to type a password with a remote: a television asks for a code at once.
    LaunchedEffect(server) { if (onTv && server != null) startQuickConnect() }
    LaunchedEffect(discoverRound) {
        if (discoverRound >= 0) {
            try {
                discovered = accounts.discover()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: BridgeException) {
                discovered = emptyList()
            }
        }
    }
    val minVersion by produceState<String?>(null) {
        value = minSupportedVersion()
    }

    val shown = unencrypted ?: server
    val quickStep = quickCode != null
    val title: String
    val subtitle: String
    when {
        quickStep -> {
            title = stringResource(R.string.login_quick_connect_title)
            subtitle = stringResource(R.string.login_quick_connect_subtitle)
        }
        shown != null -> {
            title = if (unencrypted != null) {
                stringResource(R.string.login_unencrypted_title)
            } else {
                stringResource(R.string.login_to_server, shown.serverName ?: "Jellyfin")
            }
            subtitle = stringResource(
                R.string.login_server_line,
                shown.version.ifEmpty { "?" },
                shown.host,
            )
        }
        saved.isNotEmpty() -> {
            title = stringResource(R.string.login_welcome_back)
            subtitle = stringResource(R.string.login_welcome_back_subtitle)
        }
        else -> {
            title = stringResource(R.string.login_welcome)
            subtitle = stringResource(R.string.login_welcome_subtitle)
        }
    }

    BackHandler(quickStep || shown != null || from.canCancel) {
        when {
            quickStep && !onTv -> cancelQuickConnect()
            shown != null -> changeServer()
            else -> accounts.cancelSignIn()
        }
    }
    val mascot = @Composable {
        Box(contentAlignment = Alignment.Center) {
            Box(Modifier.size(260.dp).background(Brush.radialGradient(listOf(look.glow, look.glow.copy(alpha = 0f)))))
            Mascot(if (problem != null || unencrypted != null) Face.Confused else Face.Cute, size = 128.dp)
        }
    }
    val form = @Composable {
        Column(
            Modifier
                .widthIn(max = 420.dp)
                .fillMaxWidth()
                .clip(Shapes.panel)
                .background(look.surface)
                .border(1.dp, look.surfaceBorder, Shapes.panel)
                .padding(20.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                title,
                style = Type.xxl,
                fontWeight = FontWeight.SemiBold,
                textAlign = TextAlign.Center,
            )
            Text(subtitle, color = look.inkMuted, style = Type.sm, textAlign = TextAlign.Center)
            problem?.let { Notice(it, NoticeTone.Danger, Modifier.fillMaxWidth()) }
            status?.let { Waiting(it) }

            val code = quickCode
            val pending = unencrypted
            val connected = server
            when {
                code != null -> {
                    CodeBlock(code, Modifier.fillMaxWidth())
                    Waiting(stringResource(R.string.login_waiting_approval))
                }
                pending != null -> {
                    Notice(stringResource(R.string.login_unencrypted_notice), NoticeTone.Warning, Modifier.fillMaxWidth())
                    Button(
                        stringResource(R.string.login_connect_anyway),
                        { connectAnyway() },
                        Modifier.fillMaxWidth(),
                        enabled = busy == null,
                        busy = busy == Busy.Connecting,
                    )
                    Button(
                        stringResource(R.string.widget_back),
                        { changeServer() },
                        Modifier.fillMaxWidth(),
                        kind = Kind.Quiet,
                        enabled = busy == null,
                    )
                }
                connected != null -> {
                    Field(
                        username,
                        { username = it },
                        stringResource(R.string.login_username),
                        fills = ContentType.Username,
                        enabled = busy == null,
                        action = ImeAction.Next,
                        onAction = { focus.moveFocus(FocusDirection.Down) },
                    )
                    Field(
                        password,
                        { password = it },
                        stringResource(R.string.login_password),
                        password = true,
                        fills = ContentType.Password,
                        enabled = busy == null,
                        action = ImeAction.Go,
                        onAction = { startSignIn() },
                    )
                    Button(
                        stringResource(R.string.login_sign_in),
                        { startSignIn() },
                        Modifier.fillMaxWidth(),
                        busy = busy == Busy.SigningIn,
                        enabled = busy == null || busy == Busy.SigningIn,
                    )
                    Button(
                        stringResource(R.string.login_quick_connect),
                        { startQuickConnect() },
                        Modifier.fillMaxWidth(),
                        kind = Kind.Quiet,
                        busy = busy == Busy.QuickConnect,
                        enabled = busy == null || busy == Busy.QuickConnect,
                    )
                }
                else -> {
                    for (account in saved) {
                        key(account.accountKey) {
                            AccountRow(
                                account,
                                onClick = { accounts.useAccount(account) },
                                onRemove = { forgetting = account },
                            )
                        }
                    }
                    Field(
                        address,
                        { address = it },
                        stringResource(
                            if (saved.isEmpty()) R.string.login_server_address else R.string.login_other_server,
                        ),
                        hint = stringResource(R.string.login_address_hint),
                        enabled = busy == null,
                        keyboard = KeyboardType.Uri,
                        action = ImeAction.Go,
                        onAction = { startConnect(clearError = true) },
                    )
                    if (discovered.isNotEmpty()) {
                        Text(
                            stringResource(R.string.login_found_servers),
                            Modifier.fillMaxWidth(),
                            color = look.inkMuted,
                            style = Type.sm,
                        )
                        for (found in discovered) {
                            key(found.id, found.address) {
                                DiscoveredRow(found, onClick = {
                                    address = found.address
                                    if (onTv) startConnect(clearError = true)
                                })
                            }
                        }
                    }
                    Button(
                        stringResource(R.string.login_connect),
                        { startConnect(clearError = true) },
                        Modifier.fillMaxWidth(),
                        busy = busy == Busy.Connecting,
                        enabled = busy == null || busy == Busy.Connecting,
                    )
                }
            }
        }
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            if (quickStep) {
                Button(
                    stringResource(if (onTv) R.string.login_use_password else R.string.login_cancel),
                    { cancelQuickConnect() },
                    kind = Kind.Quiet,
                )
            } else if (server != null && unencrypted == null) {
                Button(
                    stringResource(R.string.login_use_another_server),
                    { changeServer() },
                    kind = Kind.Quiet,
                )
            } else if (unencrypted == null) {
                minVersion?.let { version ->
                    Text(
                        stringResource(R.string.login_min_version, version),
                        color = look.inkMuted,
                        style = Type.xs,
                        textAlign = TextAlign.Center,
                    )
                }
            }
            if (from.canCancel) {
                Button(
                    stringResource(R.string.login_back_to_account),
                    { accounts.cancelSignIn() },
                    icon = Icons.ArrowBack,
                    kind = Kind.Quiet,
                )
            }
        }
    }
    if (tv) {
        Row(Modifier.fillMaxSize().holdsFocus().padding(horizontal = 48.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f), contentAlignment = Alignment.Center) { mascot() }
            Column(
                Modifier.weight(1.2f).verticalScroll(rememberScrollState()).padding(vertical = 27.dp, horizontal = 8.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) { form() }
        }
    } else {
        Column(
            Modifier
                .fillMaxSize()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .windowInsetsPadding(WindowInsets.safeDrawing)
                .padding(horizontal = 16.dp, vertical = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            // With the keyboard up its room goes to the form, down to the button that signs in.
            if (!WindowInsets.isImeVisible) mascot()
            form()
        }
    }

    forgetting?.let { account ->
        Confirm(
            title = stringResource(R.string.login_forget_title),
            words = stringResource(R.string.login_forget_note),
            action = stringResource(R.string.login_forget_action),
            onConfirm = {
                forgetting = null
                scope.launch { accounts.forget(account) }
            },
            onClose = { forgetting = null },
            cancel = stringResource(R.string.widget_cancel),
        )
    }
}
