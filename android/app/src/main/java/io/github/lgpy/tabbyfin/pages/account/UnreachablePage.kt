package io.github.lgpy.tabbyfin.pages.account

import io.github.lgpy.tabbyfin.ui.holdsFocus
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.Accounts
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Standing
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Face
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.Mascot
import io.github.lgpy.tabbyfin.ui.Notice
import io.github.lgpy.tabbyfin.ui.NoticeTone
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.Waiting
import io.github.lgpy.tabbyfin.ui.look

/** The saved account's server didn't answer: the mascot waits while the app tries again by itself. */
@Composable
fun UnreachablePage(accounts: Accounts, now: Standing.Unreachable) {
    Column(
        Modifier
            .fillMaxSize()
            .holdsFocus()
            .verticalScroll(rememberScrollState())
            .windowInsetsPadding(WindowInsets.safeDrawing)
            .padding(24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
    ) {
        Box(contentAlignment = Alignment.Center) {
            Box(Modifier.size(260.dp).background(Brush.radialGradient(listOf(look.glow, look.glow.copy(alpha = 0f)))))
            Mascot(Face.Confused, size = 128.dp)
        }
        Column(
            Modifier
                .widthIn(max = 420.dp)
                .fillMaxWidth()
                .clip(Shapes.panel)
                .background(look.surface)
                .border(1.dp, look.surfaceBorder, Shapes.panel)
                .padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(
                stringResource(R.string.login_welcome_back),
                style = Type.xxl,
                fontWeight = FontWeight.SemiBold,
                textAlign = TextAlign.Center,
            )
            Text(
                stringResource(R.string.shell_account_on, now.account.username, now.account.serverName ?: now.account.url),
                color = look.inkMuted,
                style = Type.sm,
                textAlign = TextAlign.Center,
            )
            Notice(now.problem, NoticeTone.Danger, Modifier.fillMaxWidth())
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                Waiting(stringResource(R.string.login_reconnect))
            }
            Button(
                stringResource(R.string.widget_retry),
                { accounts.restore(now.account, allowReconnect = true) },
                Modifier.fillMaxWidth(),
                icon = Icons.Refresh,
            )
            Button(
                stringResource(R.string.login_use_another_server),
                { accounts.signInAgain() },
                Modifier.fillMaxWidth(),
                kind = Kind.Quiet,
            )
        }
    }
}
