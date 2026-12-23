package io.github.lgpy.tabbyfin.pages

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import io.github.lgpy.tabbyfin.Accounts
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Route
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.Sheet

/** Who's signed in, the pages that are about them, and the other accounts. */
@Composable
fun AccountSheet(accounts: Accounts, onClose: () -> Unit) {
    val navigator = LocalNavigator.current
    val here = LocalSigned.current.info
    fun open(route: Route): () -> Unit = {
        onClose()
        navigator.open(route)
    }
    Sheet(null, onClose) {
        for (account in accounts.saved()) {
            val current = account.userId == here.userId && account.serverId == here.serverId
            ListRow(
                account.username,
                {
                    onClose()
                    if (!current) accounts.restore(account)
                },
                icon = Icons.AccountCircle,
                line = account.serverName ?: account.url,
                chosen = current,
            )
        }
        ListRow(stringResource(R.string.shell_downloads), open(Route.Downloads), icon = Icons.Download)
        ListRow(stringResource(R.string.shell_settings), open(Route.Settings()), icon = Icons.Settings)
    }
}
