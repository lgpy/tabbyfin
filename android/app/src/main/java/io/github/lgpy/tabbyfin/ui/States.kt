package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import kotlinx.coroutines.delay

/** How long a page waits before it says it's loading: a quick answer needs no word. */
private const val LOADING_AFTER = 250L

/** Something small under way. */
@Composable
fun Spinner(size: Dp = 24.dp, color: Color = look.brand) {
    CircularProgressIndicator(Modifier.size(size), color = color, strokeWidth = size / 10)
}

/** A page that is loading. */
@Composable
fun Loading(modifier: Modifier = Modifier) {
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        delay(LOADING_AFTER)
        shown = true
    }
    Box(modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        if (shown) Mascot(Face.Loading)
    }
}

/** A page that couldn't load, with a way to try again. */
@Composable
fun Failed(problem: String, retry: () -> Unit, modifier: Modifier = Modifier) {
    Message(problem, modifier) {
        Button(stringResource(R.string.widget_retry), retry, icon = Icons.Refresh)
    }
}

/** A page, or a part of one, with nothing on it. */
@Composable
fun Empty(words: String, modifier: Modifier = Modifier) = Message(words, modifier) {}

/** The confused mascot over a few [words], and what to do about it. */
@Composable
fun Message(words: String, modifier: Modifier = Modifier, action: @Composable () -> Unit) {
    // The mascot is in the middle, where [Loading] has it: it doesn't move when the words come.
    Column(modifier.fillMaxSize().padding(horizontal = 32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Spacer(Modifier.weight(1f))
        Mascot(Face.Confused)
        Column(
            Modifier.weight(1f).padding(top = 16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(words, color = look.inkMuted, style = Type.base, textAlign = TextAlign.Center)
            action()
        }
    }
}
