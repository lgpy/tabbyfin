package io.github.lgpy.tabbyfin.pages.player

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import io.github.lgpy.tabbyfin.bridge.PlayerState
import io.github.lgpy.tabbyfin.bridge.Skip
import io.github.lgpy.tabbyfin.ui.timeToAct
import kotlinx.coroutines.delay

/**
 * Skips what's set to skip by itself, once, with [seek]. What was skipped is here for a few seconds,
 * to undo it.
 */
@Composable
fun rememberSkipped(state: PlayerState, seek: (ULong) -> Unit): MutableState<Skip?> {
    val skipped = remember(state.item.id) { mutableStateOf<Skip?>(null) }
    val done = remember(state.item.id) { mutableSetOf<ULong>() }
    val next = state.autoSkip
    LaunchedEffect(state.item.id, next?.fromMs) {
        if (next != null && done.add(next.fromMs)) {
            skipped.value = next
            seek(next.toMs)
        }
    }
    // Not for good, even for a screen reader: what's offered next comes in its place.
    val stays = timeToAct(6_000).coerceAtMost(30_000)
    LaunchedEffect(skipped.value, stays) {
        val notice = skipped.value ?: return@LaunchedEffect
        delay(stays)
        if (skipped.value == notice) skipped.value = null
    }
    return skipped
}
