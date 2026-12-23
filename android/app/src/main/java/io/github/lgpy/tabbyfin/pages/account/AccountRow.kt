package io.github.lgpy.tabbyfin.pages.account

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.DiscoveredServerInfo
import io.github.lgpy.tabbyfin.bridge.SavedAccount
import io.github.lgpy.tabbyfin.ui.Avatar
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look

/** A saved account: its avatar, name and server, with an optional tick or remove button. */
@Composable
fun AccountRow(
    account: SavedAccount,
    onClick: (() -> Unit)?,
    modifier: Modifier = Modifier,
    chosen: Boolean = false,
    onRemove: (() -> Unit)? = null,
) {
    val look = look
    val server = account.serverName ?: account.url
    val label = stringResource(R.string.shell_account_on, account.username, server)
    val pressable = if (onClick != null) {
        Modifier
            .clickable(role = Role.Button, onClick = onClick)
            .semantics {
                contentDescription = label
                selected = chosen
            }
    } else {
        Modifier
    }
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .focusRing(Shapes.card)
            .clip(Shapes.card)
            .background(look.inset)
            .then(pressable)
            .padding(start = 12.dp, end = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Avatar(account.username, size = 36.dp)
        Column(Modifier.weight(1f).padding(vertical = 8.dp)) {
            Text(account.username, color = look.ink, style = Type.base, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(server, color = look.inkMuted, style = Type.xs, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (chosen) {
            Icon(Icons.Check, null, Modifier.padding(end = 8.dp).size(22.dp), tint = look.brand)
        }
        if (onRemove != null) {
            RoundButton(
                Icons.Close,
                stringResource(R.string.login_remove_account),
                onRemove,
                size = 48.dp,
                iconSize = 20.dp,
                frosted = false,
            )
        }
    }
}

/** A server found on the local network: choosing it fills the address field. */
@Composable
fun DiscoveredRow(server: DiscoveredServerInfo, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val look = look
    val label = stringResource(R.string.login_found_server, server.name, server.address)
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .focusRing(Shapes.card)
            .clip(Shapes.card)
            .background(look.inset)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label }
            .padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Avatar(server.name, size = 36.dp)
        Column(Modifier.weight(1f).padding(vertical = 8.dp)) {
            Text(server.name, color = look.ink, style = Type.base, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(server.address, color = look.inkMuted, style = Type.xs, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}
