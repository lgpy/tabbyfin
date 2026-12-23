package io.github.lgpy.tabbyfin.slice

import android.content.Context
import io.github.lgpy.tabbyfin.bridge.SavedAccount

/**
 * The slice's smallest-possible account persistence: the [SavedAccount]
 * metadata `restoreSession` needs on a cold launch, in the same
 * SharedPreferences file TabbyfinApp already uses for the device id.
 *
 * **No token is ever stored here.** The bridge owns the credential store
 * (Keystore ciphertext in its own `tabbyfin` SharedPreferences file plus the
 * plaintext file fallback, crates/android-bridge/src/store); the slice only
 * mirrors the non-secret record fields — url, server id, user id, username,
 * server name — exactly the fields of the bridge's `SavedAccount` DTO, which
 * mirrors core `config::SavedServer`. The bridge derives the credential
 * account key ("{server_id}/{user_id}") from serverId/userId itself.
 *
 * Policy mirrored from the egui shell (crates/app/src/app.rs
 * `finish_restore`): the record is written after a successful sign-in AND
 * after a successful restore (`remember(&session)`), and KEPT on every
 * restore failure — including `Expired`, where egui deletes only the token
 * (a `forget_account` bridge export does not exist yet, so this slice cannot
 * delete the token either; see README §4).
 */
class SavedAccountStore(context: Context) {

    private val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** The saved account, or null when no complete record exists. */
    fun load(): SavedAccount? {
        val url = prefs.getString(KEY_URL, null) ?: return null
        val serverId = prefs.getString(KEY_SERVER_ID, null) ?: return null
        val userId = prefs.getString(KEY_USER_ID, null) ?: return null
        val username = prefs.getString(KEY_USERNAME, null) ?: return null
        return SavedAccount(
            url = url,
            serverId = serverId,
            userId = userId,
            username = username,
            serverName = prefs.getString(KEY_SERVER_NAME, null),
        )
    }

    /** Persist the record after a successful sign-in or restore. */
    fun save(account: SavedAccount) {
        prefs.edit()
            .putString(KEY_URL, account.url)
            .putString(KEY_SERVER_ID, account.serverId)
            .putString(KEY_USER_ID, account.userId)
            .putString(KEY_USERNAME, account.username)
            .putString(KEY_SERVER_NAME, account.serverName)
            .apply()
    }

    private companion object {
        // Same file as TabbyfinApp's device id.
        const val PREFS = "tabbyfin_slice"
        const val KEY_URL = "saved_url"
        const val KEY_SERVER_ID = "saved_server_id"
        const val KEY_USER_ID = "saved_user_id"
        const val KEY_USERNAME = "saved_username"
        const val KEY_SERVER_NAME = "saved_server_name"
    }
}
