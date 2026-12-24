package io.github.lgpy.tabbyfin

import android.content.Context
import android.net.wifi.WifiManager
import io.github.lgpy.tabbyfin.bridge.AccountListener
import io.github.lgpy.tabbyfin.bridge.AccountUse
import io.github.lgpy.tabbyfin.bridge.AndroidBridge
import io.github.lgpy.tabbyfin.bridge.AuthoriseOutcome
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.CodedFailure
import io.github.lgpy.tabbyfin.bridge.DiscoveredServerInfo
import io.github.lgpy.tabbyfin.bridge.ReconnectBackoff
import io.github.lgpy.tabbyfin.bridge.RestoreOutcome
import io.github.lgpy.tabbyfin.bridge.SavedAccount
import io.github.lgpy.tabbyfin.bridge.ServerInfo
import io.github.lgpy.tabbyfin.bridge.SessionInfo
import io.github.lgpy.tabbyfin.bridge.currentAccount
import io.github.lgpy.tabbyfin.bridge.offlineSessionInfo
import io.github.lgpy.tabbyfin.bridge.openOfflineSession
import io.github.lgpy.tabbyfin.bridge.planAccountForget
import io.github.lgpy.tabbyfin.bridge.planAccountUse
import io.github.lgpy.tabbyfin.bridge.savedAccounts
import io.github.lgpy.tabbyfin.bridge.staysSignedIn
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Where the app stands with accounts. */
sealed interface Standing {
    /** Going back to the account used last. */
    data class Restoring(val account: SavedAccount) : Standing

    /**
     * Signing in: prefilled with the account to go back to and what went wrong, if that's why.
     * [canCancel] while a parked session waits behind the form (adding an account).
     */
    data class SignedOut(
        val account: SavedAccount? = null,
        val problem: String? = null,
        val canCancel: Boolean = false,
    ) : Standing

    /** The account is known but its server doesn't answer. Tried again on a timer. */
    data class Unreachable(val account: SavedAccount, val problem: String) : Standing

    data class SignedIn(val signed: Signed) : Standing
}

/** Who's signed in, and changing that. Used on the main thread. */
class Accounts(private val context: Context, private val bridge: AndroidBridge) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val ids = AtomicLong(1)
    private val now = MutableStateFlow<Standing>(Standing.SignedOut())
    val standing: StateFlow<Standing> = now

    private val savedNow = MutableStateFlow(savedAccounts())
    /** The saved sign-ins, most recently used first. */
    val saved: StateFlow<List<SavedAccount>> = savedNow

    private val quickConnect = MutableStateFlow<Boolean?>(null)
    /** Whether the signed-in server has Quick Connect on; null while unknown. */
    val quickConnectEnabled: StateFlow<Boolean?> = quickConnect

    /** The session kept alive behind the sign-in form while another account is added. */
    private var parked: Signed? = null
    private var restoreJob: Job? = null
    private var retryJob: Job? = null
    private var quickCheckJob: Job? = null
    private var restoreToken = 0L
    private val expiryJobs = mutableMapOf<Signed, Job>()

    private val multicast: WifiManager.MulticastLock? by lazy(LazyThreadSafetyMode.NONE) {
        context.applicationContext.getSystemService(WifiManager::class.java)
            ?.createMulticastLock("tabbyfin-discovery")
            ?.apply { setReferenceCounted(false) }
    }

    init {
        if (staysSignedIn()) {
            currentAccount()?.let { restore(it, allowReconnect = true) }
        }
    }

    /** Goes back to [account] with its saved token. */
    fun restore(account: SavedAccount, allowReconnect: Boolean = true) {
        cancelPending()
        endSessions()
        quickConnect.value = null
        quickCheckJob?.cancel()
        val token = ++restoreToken
        now.value = Standing.Restoring(account)
        restoreJob = scope.launch {
            val outcome = try {
                request { bridge.restoreSession(it, account).outcome }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (problem: BridgeException) {
                if (token != restoreToken) return@launch
                restoreJob = null
                if (allowReconnect) keepTrying(account, problem.words(context), token)
                else signInNeeded(account, problem.words(context))
                return@launch
            }
            if (token != restoreToken) return@launch
            restoreJob = null
            when (outcome) {
                is RestoreOutcome.Restored -> signedIn(outcome.session)
                RestoreOutcome.MissingToken -> signInNeeded(account, null)
                is RestoreOutcome.Expired -> {
                    deleteToken(account)
                    signInNeeded(account, outcome.error.words(context))
                }
                is RestoreOutcome.Unreachable -> {
                    if (allowReconnect) keepTrying(account, outcome.error.words(context), token)
                    else signInNeeded(account, outcome.error.words(context))
                }
                is RestoreOutcome.Failed -> signInNeeded(account, outcome.error.words(context))
            }
        }
    }

    /** Retries a server that couldn't be reached, on the timer core sets. */
    private suspend fun keepTrying(account: SavedAccount, problem: String, token: Long) {
        // What's downloaded can be watched meanwhile.
        val offline = openOffline(account)
        if (token != restoreToken) {
            offline?.live?.end()
            return
        }
        now.value = offline?.let { Standing.SignedIn(it) } ?: Standing.Unreachable(account, problem)
        val backoff = ReconnectBackoff()
        retryJob?.cancel()
        retryJob = scope.launch {
            var wait = backoff.waitMs()
            while (isActive && token == restoreToken) {
                delay(wait.toLong())
                if (token != restoreToken) return@launch
                val outcome = try {
                    request { bridge.restoreSession(it, account).outcome }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (failure: BridgeException) {
                    if (token != restoreToken) return@launch
                    if (offline == null) now.value = Standing.Unreachable(account, failure.words(context))
                    wait = backoff.failedMs()
                    continue
                }
                if (token != restoreToken) return@launch
                when (outcome) {
                    is RestoreOutcome.Restored -> {
                        // Changing sessions ends what plays.
                        offline?.playing?.first { it == null }
                        if (token != restoreToken) return@launch
                        retryJob = null
                        signedIn(outcome.session)
                        if (offline != null) {
                            (now.value as? Standing.SignedIn)?.signed?.tell(context.getString(R.string.shell_back_online))
                        }
                        return@launch
                    }
                    RestoreOutcome.MissingToken -> {
                        retryJob = null
                        signInNeeded(account, null)
                        return@launch
                    }
                    is RestoreOutcome.Expired -> {
                        deleteToken(account)
                        retryJob = null
                        signInNeeded(account, outcome.error.words(context))
                        return@launch
                    }
                    is RestoreOutcome.Unreachable -> {
                        if (offline == null) now.value = Standing.Unreachable(account, outcome.error.words(context))
                        wait = backoff.failedMs()
                    }
                    is RestoreOutcome.Failed -> {
                        retryJob = null
                        signInNeeded(account, outcome.error.words(context))
                        return@launch
                    }
                }
            }
        }
    }

    /** A session on what's downloaded for [account], if anything is. */
    private suspend fun openOffline(account: SavedAccount): Signed? = withContext(Dispatchers.IO) {
        val info = offlineSessionInfo(account) ?: return@withContext null
        val signed = Signed(info, offline = true)
        signed.live = openOfflineSession(account, signed) ?: return@withContext null
        signed
    }

    private suspend fun signInNeeded(account: SavedAccount?, problem: String?) {
        endSessions()
        now.value = Standing.SignedOut(account, problem)
        reloadSaved()
    }

    /** Asks an address what server is there, reporting a server that's still starting. */
    suspend fun probe(address: String, listener: AccountListener): ServerInfo =
        request { bridge.probeServerListening(it, address, listener) }

    /** Looks for servers on the local network. */
    suspend fun discover(): List<DiscoveredServerInfo> {
        val lock = multicast
        try {
            runCatching { lock?.acquire() }
            return request { bridge.discoverServers(it) }
        } finally {
            if (lock?.isHeld == true) lock.release()
        }
    }

    /** Signs in with a username and password on a server [probe] found. */
    suspend fun signIn(server: ServerInfo, username: String, password: String) {
        val session = request { bridge.signInWithPassword(it, server.clientHandle, username, password) }
        signedIn(session)
    }

    /** Signs in with Quick Connect on a server [probe] found, telling [listener] the code. */
    suspend fun signInWithQuickConnect(server: ServerInfo, listener: AccountListener) {
        val session = request { bridge.signInWithQuickConnect(it, server.clientHandle, listener) }
        signedIn(session)
    }

    /** A session the bridge has signed in becomes the app's. */
    private suspend fun signedIn(session: SessionInfo) {
        endSessions()
        cancelPending()
        quickConnect.value = null
        quickCheckJob?.cancel()
        val signed = withContext(Dispatchers.IO) { open(session) }
        now.value = Standing.SignedIn(signed)
        reloadSaved()
        checkQuickConnect(signed)
    }

    private fun checkQuickConnect(signed: Signed) {
        quickCheckJob?.cancel()
        quickCheckJob = scope.launch {
            val enabled = try {
                request { bridge.quickConnectEnabled(it, signed.info.sessionHandle) }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: BridgeException) {
                false
            }
            if ((now.value as? Standing.SignedIn)?.signed === signed) quickConnect.value = enabled
        }
    }

    /** Picks a saved account on the sign-in form: return to the parked one, or switch to it. */
    fun useAccount(account: SavedAccount) {
        when (planAccountUse(parked?.info?.savedAccount(), account)) {
            AccountUse.RESUME_PARKED -> cancelSignIn()
            AccountUse.SWITCH -> restore(account, allowReconnect = false)
        }
    }

    /** Authorises another device's Quick Connect code as the signed-in user. */
    suspend fun authorizeDevice(signed: Signed, typed: String): AuthoriseOutcome {
        val outcome = request { bridge.authorizeDevice(it, signed.info.sessionHandle, typed) }
        if (outcome is AuthoriseOutcome.Failed && outcome.error.code == "unauthorized") {
            expire(signed)
        }
        return outcome
    }

    /**
     * Signs the signed-in account out for good: tells the server, deletes the token and drops
     * the account from the saved sign-ins. With no other account left, the form opens prefilled.
     */
    fun signOut() {
        val signed = (now.value as? Standing.SignedIn)?.signed ?: return
        val info = signed.info
        val account = info.savedAccount()
        cancelPending()
        endSigned(signed)
        quickConnect.value = null
        quickCheckJob?.cancel()
        val remaining = savedNow.value.filterNot { it.accountKey == account.accountKey }
        savedNow.value = remaining
        now.value = Standing.SignedOut(account.takeIf { remaining.isEmpty() })
        scope.launch(Dispatchers.IO) {
            try {
                request { bridge.revokeSession(it, info.sessionHandle) }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: BridgeException) {
                // Signing out locally still goes ahead.
            }
        }
        scope.launch {
            val saved = withContext(Dispatchers.IO) {
                bridge.forgetAccount(account)
                savedAccounts()
            }
            savedNow.value = saved
            if (saved.isEmpty()) now.value = Standing.SignedOut(account)
        }
    }

    /** Forgets a saved account after the confirmation: drops it and its token, revoking it. */
    suspend fun forget(account: SavedAccount) {
        val current = withContext(Dispatchers.IO) { currentAccount() }
        val planned = planAccountForget(current, parked?.info?.savedAccount(), account)
        if (planned.wasCurrent) cancelPending()
        if (planned.wasParked) {
            parked?.let(::endSigned)
            parked = null
            val standing = now.value
            if (standing is Standing.SignedOut) now.value = standing.copy(canCancel = false)
        }
        val remaining = withContext(Dispatchers.IO) {
            bridge.forgetAccount(account)
            savedAccounts()
        }
        savedNow.value = remaining
    }

    /** Opens the sign-in form with a fresh session, ending any current or parked one. */
    fun signInAgain(account: SavedAccount? = null, problem: String? = null) {
        cancelPending()
        endSessions()
        quickConnect.value = null
        quickCheckJob?.cancel()
        now.value = Standing.SignedOut(account, problem)
        scope.launch { reloadSaved() }
    }

    /** Keeps the signed-in session running while another account signs in. */
    fun addAccount() {
        val signed = (now.value as? Standing.SignedIn)?.signed ?: return
        parked = signed
        cancelPending()
        now.value = Standing.SignedOut(canCancel = true)
        scope.launch { reloadSaved() }
    }

    /** Back to the session parked behind the sign-in form. */
    fun cancelSignIn() {
        val back = parked ?: return
        parked = null
        cancelPending()
        now.value = Standing.SignedIn(back)
        if (quickConnect.value == null) checkQuickConnect(back)
        scope.launch { reloadSaved() }
    }

    /** A session's token was refused while it was the current one: back to sign-in, token gone. */
    private fun onExpired(signed: Signed) {
        if ((now.value as? Standing.SignedIn)?.signed === signed) expire(signed)
    }

    private fun expire(signed: Signed) {
        if ((now.value as? Standing.SignedIn)?.signed !== signed) return
        val account = signed.info.savedAccount()
        cancelPending()
        endSigned(signed)
        quickConnect.value = null
        quickCheckJob?.cancel()
        deleteToken(account)
        now.value = Standing.SignedOut(account, context.getString(R.string.shell_error_expired))
        scope.launch { reloadSaved() }
    }

    private fun deleteToken(account: SavedAccount) {
        bridge.forgetToken(account)
    }

    private fun open(session: SessionInfo): Signed {
        val signed = Signed(session)
        signed.live = checkNotNull(bridge.openSession(session.sessionHandle, signed)) { "the session was just made" }
        val job = scope.launch {
            // Noted while the server still has it: some delete what they've watched.
            launch { signed.userData.drop(1).collectLatest { signed.live.keepWatched(opening = false) } }
            signed.expired.collect { expired -> if (expired) onExpired(signed) }
        }
        expiryJobs[signed] = job
        return signed
    }

    private fun endSigned(signed: Signed) {
        signed.live.end()
        expiryJobs.remove(signed)?.cancel()
    }

    private fun endSessions() {
        (now.value as? Standing.SignedIn)?.signed?.let(::endSigned)
        parked?.let(::endSigned)
        parked = null
    }

    private fun cancelPending() {
        restoreJob?.cancel()
        restoreJob = null
        retryJob?.cancel()
        retryJob = null
        restoreToken++
    }

    private suspend fun reloadSaved() {
        savedNow.value = withContext(Dispatchers.IO) { savedAccounts() }
    }

    /** Runs one of the bridge's requests, which stops when the coroutine is cancelled. */
    private suspend fun <T> request(block: suspend (ULong) -> T): T {
        val id = ids.getAndIncrement().toULong()
        return try {
            block(id)
        } catch (cancelled: CancellationException) {
            bridge.cancelRequest(id)
            throw cancelled
        }
    }
}

/** The saved-account record a signed-in identity makes, for comparing and prefilling. */
fun SessionInfo.savedAccount(): SavedAccount = SavedAccount(
    url = url,
    serverId = serverId,
    userId = userId,
    username = username,
    serverName = serverName,
    accountKey = accountKey,
)

/** What went wrong, in the app's language. */
fun BridgeException.words(context: Context): String = when (this) {
    is BridgeException.Coded -> words(context, messageId, args)
}

fun CodedFailure.words(context: Context): String = words(context, messageId, args)

/** The message [id] (a Fluent id; the resource has its name with underscores) with its [args]. */
private fun words(context: Context, id: String, args: Map<String, String>): String {
    val name = id.replace('-', '_')
    // The messages are the core's, so the name is only known now.
    @Suppress("DiscouragedApi")
    val resource = context.resources.getIdentifier(name, "string", context.packageName)
    if (resource == 0) return id
    val order = StringArgs.byMessageId[id].orEmpty()
    return context.getString(resource, *order.map { args[it].orEmpty() }.toTypedArray())
}
