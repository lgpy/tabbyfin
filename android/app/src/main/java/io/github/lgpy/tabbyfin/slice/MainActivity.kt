package io.github.lgpy.tabbyfin.slice

import android.app.Activity
import android.os.Bundle
import android.text.InputType
import android.util.Log
import android.view.View
import android.view.inputmethod.EditorInfo
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.RestoreOutcome
import io.github.lgpy.tabbyfin.bridge.RestoreResult
import io.github.lgpy.tabbyfin.bridge.SavedAccount
import io.github.lgpy.tabbyfin.bridge.SessionInfo
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.concurrent.atomic.AtomicLong

/**
 * The minimal sign-in screen: server address + Connect (probe), username,
 * masked password + Sign in, one status/error view, a Cancel control shown
 * while any request is in flight, and a saved-session restore on cold launch.
 * No browse, no playback, no settings — those are later slices.
 *
 * All user-visible strings come from the GENERATED resources
 * (android/tooling/fluent_strings.py generates the res/values, values-es and
 * values-pt-rPT strings.xml files); this file contains no hand-written
 * user-facing text. Coded bridge errors are rendered by mapping
 * BridgeException.Coded.messageId (a Fluent id) to the generated
 * string resource of the same name ( '-' -> '_' ) and formatting it with
 * Coded.args in the generated StringArgs order. The same mapping renders the
 * CodedFailure riding a RestoreOutcome variant.
 *
 * Flows:
 * - RESTORE: after a successful sign-in (and after a successful restore,
 *   mirroring egui's `remember(&session)`) the SavedAccount metadata is
 *   persisted (SavedAccountStore — never a token; the bridge owns those). On
 *   cold launch, when a record exists, restoreSession runs BEFORE the
 *   sign-in form is shown; the outcome renders per the app policy (egui
 *   `finish_restore`): Restored -> signed-in state; MissingToken -> prefilled
 *   sign-in with NO error (core's `core_error()` is None for it); Expired /
 *   Unreachable / Failed -> prefilled sign-in with the coded message, account
 *   record kept.
 * - CANCEL: the Cancel control (visible while any request is in flight)
 *   calls cancelRequest for every in-flight id; the cancelled request
 *   completes with the coded "cancelled" error, rendered like any coded
 *   error.
 * - OVERLAP: SIGN IN stays enabled while a sign-in is in flight (a
 *   verification-slice choice, not production UX — see README §4), each tap
 *   issuing a fresh requestId, so the bridge's slot supersession is
 *   exercisable: the older request completes coded "superseded" and only the
 *   newer may commit.
 *
 * Stale-response fencing: request ids increase monotonically, and a
 * completion may touch the UI only when its id is newer than every
 * already-rendered completion of its slot (claimRender) — a superseded/cancelled older
 * request can never overwrite a newer request's result.
 *
 * Cancellation contract (bindings doc): Kotlin coroutine cancellation does NOT
 * cancel Rust work — onDestroy pairs every in-flight requestId with
 * cancelRequest before cancelling the scope. restoreSession is launched on
 * Dispatchers.IO because its credential-store load is blocking on the
 * calling thread (bindings doc).
 *
 * Log lines (tag TabbyfinSlice) carry only request ids and static machine
 * codes/outcome labels — never tokens, passwords, account keys or urls — so
 * the logcat secret scan stays clean.
 */
class MainActivity : Activity() {

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val requestCounter = AtomicLong(1)

    /** In-flight request ids; main-thread confined (all mutations on Dispatchers.Main). */
    private val inFlight = mutableSetOf<ULong>()

    /** Opaque handle of the probed client; sign-in is disabled until it exists. */
    private var clientHandle: ULong? = null

    /**
     * Newest rendered request id per logical slot; older completions of the same
     * slot are fenced out. Probes and sessions are separate slots, as in the
     * bridge: a probe that finishes late must not hide a committed sign-in.
     */
    private val lastRendered = mutableMapOf<Slot, ULong>()

    private lateinit var savedAccounts: SavedAccountStore

    private lateinit var formLayout: LinearLayout
    private lateinit var addressField: EditText
    private lateinit var usernameField: EditText
    private lateinit var passwordField: EditText
    private lateinit var connectButton: Button
    private lateinit var signInButton: Button
    private lateinit var cancelButton: Button
    private lateinit var anotherServerButton: Button
    private lateinit var statusView: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val density = resources.displayMetrics.density
        val pad = (16 * density).toInt()
        val gap = (8 * density).toInt()

        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }

        // The sign-in form lives in its own container so the restore flow can
        // hide it (restore runs BEFORE the sign-in screen is shown) and the
        // signed-in state can replace it.
        formLayout = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        layout.addView(formLayout)

        fun label(text: String) {
            formLayout.addView(TextView(this@MainActivity).apply {
                setText(text)
                setPadding(0, gap, 0, 0)
            })
        }

        label(tr("login-server-address"))
        addressField = EditText(this).apply {
            hint = tr("login-address-hint")
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            setSingleLine()
            imeOptions = EditorInfo.IME_ACTION_GO
            setOnEditorActionListener { _, actionId, _ ->
                if (actionId == EditorInfo.IME_ACTION_GO) {
                    probe()
                    true
                } else {
                    false
                }
            }
        }
        formLayout.addView(addressField)

        connectButton = Button(this).apply {
            text = tr("login-connect")
            setOnClickListener { probe() }
        }
        formLayout.addView(connectButton)

        label(tr("login-username"))
        usernameField = EditText(this).apply {
            inputType = InputType.TYPE_CLASS_TEXT
            setSingleLine()
            imeOptions = EditorInfo.IME_ACTION_NEXT
        }
        formLayout.addView(usernameField)

        label(tr("login-password"))
        passwordField = EditText(this).apply {
            // Masked password field. setSingleLine() MUST run before inputType:
            // setSingleLine() installs SingleLineTransformationMethod, which
            // replaces the PasswordTransformationMethod that the password
            // inputType applies — with this order the password would render
            // in cleartext (found on-emulator: field showed the typed
            // password, uiautomator reported password="false").
            setSingleLine()
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            imeOptions = EditorInfo.IME_ACTION_DONE
            setOnEditorActionListener { _, actionId, _ ->
                if (actionId == EditorInfo.IME_ACTION_DONE) {
                    signIn()
                    true
                } else {
                    false
                }
            }
        }
        formLayout.addView(passwordField)

        signInButton = Button(this).apply {
            text = tr("login-sign-in")
            isEnabled = false // until a probe returns a client handle
            setOnClickListener { signIn() }
        }
        formLayout.addView(signInButton)

        // Outside the form container: visible while the form is hidden.
        cancelButton = Button(this).apply {
            text = tr("login-cancel")
            visibility = View.GONE
            setOnClickListener { cancelInFlight() }
        }
        layout.addView(cancelButton)

        anotherServerButton = Button(this).apply {
            text = tr("login-use-another-server")
            visibility = View.GONE
            setOnClickListener { showForm(null, null) }
        }
        layout.addView(anotherServerButton)

        statusView = TextView(this).apply { setPadding(0, gap, 0, 0) }
        layout.addView(statusView)

        // Android 15+ draws edge to edge: without the insets the first control
        // sits under the status bar, which takes its taps.
        layout.setOnApplyWindowInsetsListener { view, insets ->
            @Suppress("DEPRECATION") // the type-based getters need API 30; minSdk is 26
            view.setPadding(
                pad + insets.systemWindowInsetLeft,
                pad + insets.systemWindowInsetTop,
                pad + insets.systemWindowInsetRight,
                pad + insets.systemWindowInsetBottom,
            )
            insets
        }
        setContentView(layout)

        savedAccounts = SavedAccountStore(applicationContext)
        showForm(null, null)
        // Cold launch with a saved account: restore BEFORE the sign-in
        // screen is shown (showRestoring hides the form synchronously).
        savedAccounts.load()?.let { startRestore(it) }
    }

    override fun onDestroy() {
        // Coroutine cancellation does NOT cancel Rust work: cancel every
        // in-flight request explicitly, then cancel the scope.
        val bridge = app().bridgeOrNull
        if (bridge != null) {
            for (id in inFlight) {
                bridge.cancelRequest(id)
            }
        }
        inFlight.clear()
        scope.cancel()
        super.onDestroy()
    }

    /** Probe the entered address; on success the client handle enables sign-in. */
    private fun probe() {
        val address = addressField.text.toString().trim()
        if (address.isEmpty()) {
            statusView.text = tr("login-address-required")
            return
        }
        val requestId = nextRequestId()
        inFlight.add(requestId)
        updateCancelVisibility()
        connectButton.isEnabled = false
        statusView.text = ""
        Log.i(TAG, "probe start requestId=$requestId")
        scope.launch {
            try {
                val info = app().bridge.probeServer(requestId, address)
                clientHandle = info.clientHandle
                signInButton.isEnabled = true
                Log.i(TAG, "probe result requestId=$requestId outcome=ok")
                if (claimRender(Slot.PROBE, requestId)) {
                    statusView.text = tr(
                        "login-server-line",
                        mapOf("version" to info.version, "host" to info.url),
                    )
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: BridgeException.Coded) {
                Log.i(TAG, "probe error requestId=$requestId code=${e.code}")
                if (claimRender(Slot.PROBE, requestId)) {
                    statusView.text = tr(e.messageId, e.args)
                }
            } catch (e: Exception) {
                // Non-coded failure (e.g. a UniFFI checksum mismatch): show the
                // type only — never a raw message that could echo server data.
                if (claimRender(Slot.PROBE, requestId)) {
                    statusView.text = e.javaClass.simpleName
                }
            } finally {
                inFlight.remove(requestId)
                connectButton.isEnabled = true
                updateCancelVisibility()
            }
        }
    }

    /**
     * Sign in on the probed client; the token is stored bridge-side and the
     * account metadata slice-side. SIGN IN stays enabled while a sign-in is
     * in flight (overlap/supersession exposure — see the class doc), so this
     * never disables the button; each tap issues a fresh requestId.
     */
    private fun signIn() {
        val handle = clientHandle
        if (handle == null) {
            // The button is disabled until a probe succeeds; guard anyway.
            statusView.text = tr("login-address-required")
            return
        }
        val username = usernameField.text.toString().trim()
        if (username.isEmpty()) {
            statusView.text = tr("login-username-required")
            return
        }
        val password = passwordField.text.toString()
        val requestId = nextRequestId()
        inFlight.add(requestId)
        updateCancelVisibility()
        Log.i(TAG, "sign-in start requestId=$requestId")
        scope.launch {
            try {
                val session = app().bridge.signInWithPassword(requestId, handle, username, password)
                savedAccounts.save(session.toSavedAccount())
                Log.i(TAG, "sign-in result requestId=$requestId outcome=committed")
                if (claimRender(Slot.SESSION, requestId)) {
                    showSignedIn(session.username)
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: BridgeException.Coded) {
                Log.i(TAG, "sign-in error requestId=$requestId code=${e.code}")
                if (claimRender(Slot.SESSION, requestId)) {
                    statusView.text = tr(e.messageId, e.args)
                }
            } catch (e: Exception) {
                if (claimRender(Slot.SESSION, requestId)) {
                    statusView.text = e.javaClass.simpleName
                }
            } finally {
                inFlight.remove(requestId)
                updateCancelVisibility()
            }
        }
    }

    /**
     * Restore the saved account's session on cold launch. Launched on
     * Dispatchers.IO: the credential-store load is blocking on the calling
     * thread before the request registers (bindings doc).
     */
    private fun startRestore(account: SavedAccount) {
        val requestId = nextRequestId()
        inFlight.add(requestId)
        updateCancelVisibility()
        showRestoring()
        Log.i(TAG, "restore start requestId=$requestId")
        scope.launch(Dispatchers.IO) {
            try {
                val result = app().bridge.restoreSession(requestId, account)
                withContext(Dispatchers.Main) { onRestoreResult(requestId, result, account) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: BridgeException.Coded) {
                withContext(Dispatchers.Main) {
                    Log.i(TAG, "restore error requestId=$requestId code=${e.code}")
                    if (claimRender(Slot.SESSION, requestId)) {
                        showForm(account, tr(e.messageId, e.args))
                    }
                }
            } catch (e: Exception) {
                withContext(Dispatchers.Main) {
                    if (claimRender(Slot.SESSION, requestId)) {
                        showForm(account, e.javaClass.simpleName)
                    }
                }
            } finally {
                withContext(Dispatchers.Main) {
                    inFlight.remove(requestId)
                    updateCancelVisibility()
                }
            }
        }
    }

    /** Render a completed restore per the app policy (egui `finish_restore`). */
    private fun onRestoreResult(requestId: ULong, result: RestoreResult, account: SavedAccount) {
        when (val outcome = result.outcome) {
            is RestoreOutcome.Restored -> {
                val session = outcome.session
                // egui's finish_restore remembers the restored session.
                savedAccounts.save(session.toSavedAccount())
                Log.i(TAG, "restore result requestId=$requestId outcome=restored")
                if (claimRender(Slot.SESSION, requestId)) {
                    showSignedIn(session.username)
                }
            }
            RestoreOutcome.MissingToken -> {
                // No CodedFailure rides this variant, and the app policy
                // renders NO error for it (egui: `failure.core_error()` is
                // None for MissingToken) — just the prefilled sign-in screen.
                Log.i(TAG, "restore result requestId=$requestId outcome=no-credential")
                if (claimRender(Slot.SESSION, requestId)) {
                    showForm(account, null)
                }
            }
            is RestoreOutcome.Expired -> {
                // Policy: the account record is KEPT. Token removal needs a
                // forget_account export (a later slice); the bridge does not
                // delete the token here either (bindings doc).
                Log.i(TAG, "restore result requestId=$requestId outcome=${outcome.error.code}")
                if (claimRender(Slot.SESSION, requestId)) {
                    showForm(account, tr(outcome.error.messageId, outcome.error.args))
                }
            }
            is RestoreOutcome.Unreachable -> {
                // Policy: token and record are kept (offline reconnect is a
                // later slice); the coded message renders.
                Log.i(TAG, "restore result requestId=$requestId outcome=${outcome.error.code}")
                if (claimRender(Slot.SESSION, requestId)) {
                    showForm(account, tr(outcome.error.messageId, outcome.error.args))
                }
            }
            is RestoreOutcome.Failed -> {
                Log.i(TAG, "restore result requestId=$requestId outcome=${outcome.error.code}")
                if (claimRender(Slot.SESSION, requestId)) {
                    showForm(account, tr(outcome.error.messageId, outcome.error.args))
                }
            }
        }
    }

    /** Cancel every in-flight request; each completes with the coded "cancelled" error. */
    private fun cancelInFlight() {
        val bridge = app().bridgeOrNull ?: return
        for (id in inFlight) {
            Log.i(TAG, "cancel requestId=$id")
            bridge.cancelRequest(id)
        }
    }

    /** The sign-in form, optionally prefilled from the saved account, with a status message. */
    private fun showForm(prefill: SavedAccount?, message: String?) {
        formLayout.visibility = View.VISIBLE
        anotherServerButton.visibility = View.GONE
        if (prefill != null) {
            addressField.setText(prefill.url)
            usernameField.setText(prefill.username)
        }
        statusView.text = message ?: ""
    }

    /** The in-flight restore state: the sign-in form is NOT shown yet. */
    private fun showRestoring() {
        formLayout.visibility = View.GONE
        anotherServerButton.visibility = View.GONE
        statusView.text = tr("login-restoring")
    }

    /** The signed-in state (reached by sign-in success and by Restored). */
    private fun showSignedIn(username: String) {
        formLayout.visibility = View.GONE
        anotherServerButton.visibility = View.VISIBLE
        statusView.text = tr("login-welcome-back") + " " + username
    }

    private fun updateCancelVisibility() {
        cancelButton.visibility = if (inFlight.isEmpty()) View.GONE else View.VISIBLE
    }

    /**
     * Fence stale completions: a request may touch the UI only when its id is
     * newer than every already-rendered completion of its slot, so a superseded or
     * cancelled older request can never overwrite a newer request's result.
     */
    private fun claimRender(slot: Slot, requestId: ULong): Boolean {
        if (requestId <= (lastRendered[slot] ?: 0uL)) return false
        lastRendered[slot] = requestId
        return true
    }

    private enum class Slot { PROBE, SESSION }

    private fun nextRequestId(): ULong = requestCounter.getAndIncrement().toULong()

    private fun SessionInfo.toSavedAccount() = SavedAccount(
        url = url,
        serverId = serverId,
        userId = userId,
        username = username,
        serverName = serverName,
    )

    private fun app(): TabbyfinApp = application as TabbyfinApp

    /**
     * Render a Fluent message id as a localized string. The id maps to the
     * generated resource of the same name with '-' replaced by '_' (Android
     * resource names cannot contain '-'); format args are applied in the
     * generated StringArgs order. Unknown ids render as the raw id — a visible
     * failure, never a silent empty string.
     */
    private fun tr(messageId: String, args: Map<String, String> = emptyMap()): String {
        val resId = resources.getIdentifier(messageId.replace('-', '_'), "string", packageName)
        if (resId == 0) {
            return messageId
        }
        val order = StringArgs.byMessageId[messageId].orEmpty()
        if (order.isEmpty()) {
            return getString(resId)
        }
        val formatArgs = order.map { name -> args[name] ?: "{$name}" }.toTypedArray()
        return try {
            getString(resId, *formatArgs)
        } catch (e: RuntimeException) {
            // Format mismatch must never crash the screen; show the raw text.
            getString(resId)
        }
    }

    private companion object {
        /** Log tag; lines carry only request ids and static codes (see class doc). */
        const val TAG = "TabbyfinSlice"
    }
}
