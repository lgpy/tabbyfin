package io.github.lgpy.tabbyfin.slice

import android.app.Activity
import android.os.Bundle
import android.text.InputType
import android.view.inputmethod.EditorInfo
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView
import io.github.lgpy.tabbyfin.bridge.BridgeException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import java.util.concurrent.atomic.AtomicLong

/**
 * The minimal sign-in screen: server address + Connect (probe), username,
 * masked password + Sign in, and one status/error view. No browse, no
 * playback, no settings — those are later slices.
 *
 * All user-visible strings come from the GENERATED resources
 * (android/tooling/fluent_strings.py generates the res/values, values-es and
 * values-pt-rPT strings.xml files); this file contains no hand-written
 * user-facing text. Coded bridge errors are rendered by mapping
 * BridgeException.Coded.messageId (a Fluent id) to the generated
 * string resource of the same name ( '-' -> '_' ) and formatting it with
 * Coded.args in the generated StringArgs order.
 *
 * Cancellation contract (bindings doc): Kotlin coroutine cancellation does NOT
 * cancel Rust work — onDestroy pairs every in-flight requestId with
 * cancelRequest before cancelling the scope.
 */
class MainActivity : Activity() {

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val requestCounter = AtomicLong(1)

    /** In-flight request ids; main-thread confined (all mutations on Dispatchers.Main). */
    private val inFlight = mutableSetOf<ULong>()

    /** Opaque handle of the probed client; sign-in is disabled until it exists. */
    private var clientHandle: ULong? = null

    private lateinit var addressField: EditText
    private lateinit var usernameField: EditText
    private lateinit var passwordField: EditText
    private lateinit var connectButton: Button
    private lateinit var signInButton: Button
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

        fun label(text: String) {
            layout.addView(TextView(this@MainActivity).apply {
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
        layout.addView(addressField)

        connectButton = Button(this).apply {
            text = tr("login-connect")
            setOnClickListener { probe() }
        }
        layout.addView(connectButton)

        label(tr("login-username"))
        usernameField = EditText(this).apply {
            inputType = InputType.TYPE_CLASS_TEXT
            setSingleLine()
            imeOptions = EditorInfo.IME_ACTION_NEXT
        }
        layout.addView(usernameField)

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
        layout.addView(passwordField)

        signInButton = Button(this).apply {
            text = tr("login-sign-in")
            isEnabled = false // until a probe returns a client handle
            setOnClickListener { signIn() }
        }
        layout.addView(signInButton)

        statusView = TextView(this).apply { setPadding(0, gap, 0, 0) }
        layout.addView(statusView)

        setContentView(layout)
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
        connectButton.isEnabled = false
        statusView.text = ""
        scope.launch {
            try {
                val info = app().bridge.probeServer(requestId, address)
                clientHandle = info.clientHandle
                signInButton.isEnabled = true
                statusView.text = tr(
                    "login-server-line",
                    mapOf("version" to info.version, "host" to info.url),
                )
            } catch (e: CancellationException) {
                throw e
            } catch (e: BridgeException.Coded) {
                statusView.text = tr(e.messageId, e.args)
            } catch (e: Exception) {
                // Non-coded failure (e.g. a UniFFI checksum mismatch): show the
                // type only — never a raw message that could echo server data.
                statusView.text = e.javaClass.simpleName
            } finally {
                inFlight.remove(requestId)
                connectButton.isEnabled = true
            }
        }
    }

    /** Sign in on the probed client; the token is stored bridge-side. */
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
        signInButton.isEnabled = false
        scope.launch {
            try {
                val session = app().bridge.signInWithPassword(requestId, handle, username, password)
                statusView.text = tr("login-welcome-back") + " " + session.username
            } catch (e: CancellationException) {
                throw e
            } catch (e: BridgeException.Coded) {
                statusView.text = tr(e.messageId, e.args)
            } catch (e: Exception) {
                statusView.text = e.javaClass.simpleName
            } finally {
                inFlight.remove(requestId)
                signInButton.isEnabled = true
            }
        }
    }

    private fun nextRequestId(): ULong = requestCounter.getAndIncrement().toULong()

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
}
