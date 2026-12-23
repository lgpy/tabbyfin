package io.github.lgpy.tabbyfin.pages.menus

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.bridge.AdjustStep
import io.github.lgpy.tabbyfin.bridge.InfoRow
import io.github.lgpy.tabbyfin.bridge.PlayerMenuData
import io.github.lgpy.tabbyfin.ui.PlayerSheet
import io.github.lgpy.tabbyfin.ui.SheetFailed
import io.github.lgpy.tabbyfin.ui.SheetLoading
import io.github.lgpy.tabbyfin.ui.Step
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look

/** A player menu's sheet, holding its loading and failed states around the rows it loaded. */
@Composable
internal fun MenuSheet(
    title: String,
    onClose: () -> Unit,
    data: PlayerMenuData?,
    problem: String?,
    onRetry: () -> Unit,
    content: LazyListScope.(PlayerMenuData) -> Unit,
) {
    PlayerSheet(title, onClose) {
        val shown = data
        val failure = problem
        if (shown == null) {
            if (failure != null) {
                item(key = "sheet-problem") { SheetFailed(failure, onRetry) }
            } else {
                item(key = "sheet-loading") { SheetLoading() }
            }
        } else {
            content(shown)
        }
    }
}

/** One line of playback information: its label and its value. */
@Composable
internal fun MenuInfoRow(row: InfoRow, modifier: Modifier = Modifier) {
    val look = look
    Row(
        modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text(row.label, Modifier.weight(0.42f), color = look.inkMuted, style = Type.sm)
        Text(row.value, Modifier.weight(0.58f), color = look.ink, style = Type.sm)
    }
}

/** A quieter line of words in a menu, such as the item a dialog is about. */
@Composable
internal fun MenuNote(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
        color = look.inkMuted,
        style = Type.sm,
    )
}

/** A stepper press as the bridge takes it. */
internal fun Step.bridge(): AdjustStep = when (this) {
    Step.Down -> AdjustStep.DOWN
    Step.Up -> AdjustStep.UP
    Step.Reset -> AdjustStep.RESET
}
