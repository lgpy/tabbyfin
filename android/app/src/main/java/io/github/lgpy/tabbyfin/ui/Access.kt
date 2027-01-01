package io.github.lgpy.tabbyfin.ui

import android.content.Context
import android.view.accessibility.AccessibilityManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.platform.LocalContext

/** Whether a screen reader has the touch screen: a finger explores it, and a double tap presses. */
@Composable
fun screenRead(): Boolean {
    val manager = accessibility()
    var on by remember(manager) { mutableStateOf(manager.isTouchExplorationEnabled) }
    DisposableEffect(manager) {
        val listener = AccessibilityManager.TouchExplorationStateChangeListener { on = it }
        manager.addTouchExplorationStateChangeListener(listener)
        onDispose { manager.removeTouchExplorationStateChangeListener(listener) }
    }
    return on
}

/** Whether any accessibility service is on, as for a switch or the voice: a gesture may be out of reach. */
@Composable
fun assisted(): Boolean {
    val manager = accessibility()
    var on by remember(manager) { mutableStateOf(manager.isEnabled) }
    DisposableEffect(manager) {
        val listener = AccessibilityManager.AccessibilityStateChangeListener { on = it }
        manager.addAccessibilityStateChangeListener(listener)
        onDispose { manager.removeAccessibilityStateChangeListener(listener) }
    }
    return on
}

/**
 * How long controls that go away by themselves stay, in milliseconds: [usual], or as long as the
 * system's *Time to take action* asks for. With a screen reader they don't go away.
 */
@Composable
fun timeToAct(usual: Long): Long {
    if (screenRead()) return Long.MAX_VALUE
    return LocalAccessibilityManager.current?.calculateRecommendedTimeoutMillis(
        usual,
        containsIcons = true,
        containsText = true,
        containsControls = true,
    ) ?: usual
}

@Composable
private fun accessibility(): AccessibilityManager {
    val context = LocalContext.current
    return remember(context) { context.getSystemService(Context.ACCESSIBILITY_SERVICE) as AccessibilityManager }
}
