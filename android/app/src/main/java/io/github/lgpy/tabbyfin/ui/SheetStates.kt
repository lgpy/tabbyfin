package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R

/** A small spinner in a sheet while its first answer is on its way. */
@Composable
fun SheetLoading() {
    Box(Modifier.fillMaxWidth().heightIn(min = 96.dp), contentAlignment = Alignment.Center) {
        Spinner()
    }
}

/** A sheet that says why it has nothing to pick, and what can be done about it. */
@Composable
fun SheetMessage(words: String, modifier: Modifier = Modifier, action: (@Composable () -> Unit)? = null) {
    Column(
        modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(words, color = look.inkMuted, style = Type.base, textAlign = TextAlign.Center)
        action?.invoke()
    }
}

/** A sheet that couldn't load what it shows, with a way to try again. */
@Composable
fun SheetFailed(problem: String, retry: () -> Unit) {
    SheetMessage(problem) {
        Button(stringResource(R.string.widget_retry), retry, icon = Icons.Refresh)
    }
}
