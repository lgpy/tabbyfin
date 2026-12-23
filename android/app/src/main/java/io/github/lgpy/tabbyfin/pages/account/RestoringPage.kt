package io.github.lgpy.tabbyfin.pages.account

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.ui.Face
import io.github.lgpy.tabbyfin.ui.Mascot
import io.github.lgpy.tabbyfin.ui.look

/** Going back to the saved account on launch: the mascot in its glow, while the token is checked. */
@Composable
fun RestoringPage() {
    val label = stringResource(R.string.login_restoring)
    Box(
        Modifier.fillMaxSize().semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.size(320.dp).background(Brush.radialGradient(listOf(look.glow, look.glow.copy(alpha = 0f)))))
        Mascot(Face.Loading, size = 160.dp)
    }
}
