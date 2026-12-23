package io.github.lgpy.tabbyfin

import android.content.Context
import io.github.lgpy.tabbyfin.bridge.AndroidBridge
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.CodedFailure
import io.github.lgpy.tabbyfin.bridge.RestoreOutcome
import io.github.lgpy.tabbyfin.bridge.SavedAccount
import io.github.lgpy.tabbyfin.bridge.ServerInfo
import io.github.lgpy.tabbyfin.bridge.SessionInfo
import io.github.lgpy.tabbyfin.bridge.savedAccounts
import io.github.lgpy.tabbyfin.bridge.staysSignedIn
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/** Where the app stands with accounts. */
sealed interface Standing {
    /** Going back to the account used last. */
    data class Restoring(val account: SavedAccount) : Standing

    /** Signing in: with the account that couldn't be gone back to, and why, if that's why. */
    data class SignedOut(val account: SavedAccount? = null, val problem: String? = null) : Standing

    /** The account is known but its server doesn't answer. */
    data class Unreachable(val account: SavedAccount, val problem: String) : Standing

    data class SignedIn(val signed: Signed) : Standing
}

/** Who's signed in, and changing that. Used on the main thread. */
class Accounts(private val context: Context, private val bridge: AndroidBridge) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val ids = AtomicLong(1)
    private val now = MutableStateFlow<Standing>(Standing.SignedOut())
    val standing: StateFlow<Standing> = now

    init {
        val last = savedAccounts().firstOrNull()
        if (last != null && staysSignedIn()) restore(last)
    }

    fun saved(): List<SavedAccount> = savedAccounts()

    /** Goes back to an account with its saved token. */
    fun restore(account: SavedAccount) {
        leave()
        now.value = Standing.Restoring(account)
        scope.launch {
            val outcome = try {
                request { bridge.restoreSession(it, account).outcome }
            } catch (problem: BridgeException) {
                now.value = Standing.Unreachable(account, problem.words(context))
                return@launch
            }
            now.value = when (outcome) {
                is RestoreOutcome.Restored -> Standing.SignedIn(open(outcome.session))
                RestoreOutcome.MissingToken -> Standing.SignedOut(account)
                is RestoreOutcome.Expired -> Standing.SignedOut(account, outcome.error.words(context))
                is RestoreOutcome.Unreachable -> Standing.Unreachable(account, outcome.error.words(context))
                is RestoreOutcome.Failed -> Standing.Unreachable(account, outcome.error.words(context))
            }
        }
    }

    /** Asks an address what server is there. Throws a [BridgeException] when there's none. */
    suspend fun find(address: String): ServerInfo = request { bridge.probeServer(it, address) }

    /** Signs in on a server [find] found. Throws a [BridgeException] when it's refused. */
    suspend fun signIn(server: ServerInfo, username: String, password: String) {
        val session = request { bridge.signInWithPassword(it, server.clientHandle, username, password) }
        signedIn(session)
    }

    /** A session the bridge has signed in some other way becomes the app's. */
    fun signedIn(session: SessionInfo) {
        leave()
        now.value = Standing.SignedIn(open(session))
    }

    /** Shows signing in, leaving any session. */
    fun signInAgain(account: SavedAccount? = null, problem: String? = null) {
        leave()
        now.value = Standing.SignedOut(account, problem)
    }

    private fun open(session: SessionInfo): Signed {
        val signed = Signed(session)
        signed.live = checkNotNull(bridge.openSession(session.sessionHandle, signed)) { "the session was just made" }
        scope.launch {
            signed.expired.collect { expired ->
                if (expired && (now.value as? Standing.SignedIn)?.signed === signed) {
                    signInAgain(savedAccounts().firstOrNull(), context.getString(R.string.shell_error_expired))
                }
            }
        }
        return signed
    }

    private fun leave() {
        (now.value as? Standing.SignedIn)?.signed?.live?.end()
    }

    /** Runs one of the bridge's requests, which stops when the coroutine is cancelled. */
    private suspend fun <T> request(block: suspend (ULong) -> T): T {
        val id = ids.getAndIncrement().toULong()
        try {
            return block(id)
        } catch (cancelled: CancellationException) {
            bridge.cancelRequest(id)
            throw cancelled
        }
    }
}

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
