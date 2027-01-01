package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.rememberScrollableState
import androidx.compose.foundation.gestures.scrollable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.PageRefresh
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.topRoom
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The least a refresh shows for: one that's answered at once would only flicker. */
private const val SEEN = 500L

/**
 * A page that asks the server again when it's pulled down. [refresh] does it, keeping what's on
 * screen meanwhile, and gives back what went wrong. Without the gesture it's in the account's
 * sheet, and in the top row while an accessibility service is on. A remote can't pull.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Pulls(refresh: suspend () -> String?, content: @Composable BoxScope.() -> Unit) {
    if (tv) {
        Box(Modifier.fillMaxSize(), content = content)
        return
    }
    val signed = LocalSigned.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val asks by rememberUpdatedState(refresh)
    var busy by remember { mutableStateOf(false) }
    val pulled: () -> Unit = remember(signed, context, scope) {
        {
            if (!busy) {
                busy = true
                scope.launch {
                    try {
                        val seen = launch { delay(SEEN) }
                        asks()?.let { signed.say(context.getString(R.string.page_refresh_failed, it)) }
                        seen.join()
                    } finally {
                        busy = false
                    }
                }
            }
        }
    }
    PageRefresh(pulled)
    val state = rememberPullToRefreshState()
    PullToRefreshBox(
        isRefreshing = busy,
        onRefresh = pulled,
        modifier = Modifier.fillMaxSize(),
        state = state,
        indicator = {
            PullToRefreshDefaults.Indicator(
                state = state,
                isRefreshing = busy,
                modifier = Modifier.align(Alignment.TopCenter).padding(top = topRoom()),
                containerColor = look.surface,
                color = look.brand,
            )
        },
        content = content,
    )
}

/** Lets something that doesn't scroll be pulled, in [Pulls]. */
@Composable
fun Modifier.pullable(): Modifier = scrollable(rememberScrollableState { 0f }, Orientation.Vertical)
