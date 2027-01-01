package io.github.lgpy.tabbyfin.pages

import io.github.lgpy.tabbyfin.ui.wide
import io.github.lgpy.tabbyfin.ui.tv
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.lgpy.tabbyfin.Accounts
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Route
import io.github.lgpy.tabbyfin.bridge.SavedAccount
import io.github.lgpy.tabbyfin.pages.account.AccountRow
import io.github.lgpy.tabbyfin.pages.account.AuthoriseDevice
import io.github.lgpy.tabbyfin.ui.Avatar
import io.github.lgpy.tabbyfin.ui.Confirm
import io.github.lgpy.tabbyfin.ui.Hairline
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.Notice
import io.github.lgpy.tabbyfin.ui.NoticeTone
import io.github.lgpy.tabbyfin.ui.Sheet
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Who's signed in, the saved accounts to switch to, authorising a device, and signing out. */
@Composable
fun AccountSheet(accounts: Accounts, onClose: () -> Unit) {
    val navigator = LocalNavigator.current
    val signed = LocalSigned.current
    val info = signed.info
    val saved by accounts.saved.collectAsStateWithLifecycle()
    val quickConnect by accounts.quickConnectEnabled.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    var forgetting by remember { mutableStateOf<SavedAccount?>(null) }
    var authorising by remember { mutableStateOf(false) }
    var authorised by remember { mutableStateOf(false) }
    var together by remember { mutableStateOf(false) }

    LaunchedEffect(authorised) {
        if (authorised) {
            delay(4_000)
            authorised = false
        }
    }
    fun open(route: Route): () -> Unit = {
        onClose()
        navigator.open(route)
    }

    if (together) return SyncPlayGroups(onClose)
    Sheet(null, onClose) {
        Column(
            Modifier.fillMaxWidth().padding(vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            val several = saved.takeIf { it.size > 1 }.orEmpty()
            // With others to switch to, the list says who it is.
            if (several.isEmpty()) Row(
                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Avatar(info.username, size = 44.dp, style = Type.lg)
                Column(Modifier.weight(1f)) {
                    Text(
                        info.username,
                        color = look.ink,
                        style = Type.base,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        info.serverName ?: info.url,
                        color = look.inkMuted,
                        style = Type.xs,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            if (authorised) {
                Notice(
                    stringResource(R.string.dialog_authorise_done),
                    NoticeTone.Success,
                    Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
                )
            }
            for (account in several) {
                val current = account.accountKey == info.accountKey
                AccountRow(
                    account,
                    onClick = {
                        onClose()
                        if (!current) accounts.useAccount(account)
                    },
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 2.dp),
                    chosen = current,
                    onRemove = if (current) null else {
                        { forgetting = account }
                    },
                )
            }
            Hairline(Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
            navigator.current.refresh?.let { refresh ->
                ListRow(stringResource(R.string.shell_refresh), { onClose(); refresh() }, icon = Icons.Refresh)
            }
            if (!tv) ListRow(stringResource(R.string.shell_downloads), open(Route.Downloads), icon = Icons.Download)
            // A tablet has it in its top row.
            if (!tv && !wide && !signed.offline) {
                ListRow(stringResource(R.string.shell_syncplay), { together = true }, icon = Icons.Groups)
            }
            if (quickConnect == true) {
                ListRow(
                    stringResource(R.string.shell_authorise_device),
                    { authorising = true },
                    icon = Icons.Phonelink,
                )
            }
            ListRow(
                stringResource(R.string.shell_add_account),
                {
                    onClose()
                    accounts.addAccount()
                },
                icon = Icons.Add,
            )
            ListRow(stringResource(R.string.shell_settings), open(Route.Settings()), icon = Icons.Settings)
            Hairline(Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
            ListRow(
                stringResource(R.string.shell_sign_out),
                {
                    onClose()
                    accounts.signOut()
                },
                icon = Icons.Logout,
            )
        }
    }

    if (authorising) {
        AuthoriseDevice(
            signed,
            accounts,
            onDone = {
                authorising = false
                authorised = true
            },
            onClose = { authorising = false },
        )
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
