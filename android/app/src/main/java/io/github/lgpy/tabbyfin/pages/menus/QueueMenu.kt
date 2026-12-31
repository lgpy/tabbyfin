package io.github.lgpy.tabbyfin.pages.menus

import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.PlayerCommand
import io.github.lgpy.tabbyfin.bridge.PlayerMenuData
import io.github.lgpy.tabbyfin.bridge.PlayerState
import io.github.lgpy.tabbyfin.bridge.Repeat
import io.github.lgpy.tabbyfin.pages.SaveQueueSheet
import io.github.lgpy.tabbyfin.ui.Hairline
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.SheetMessage
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look

/** What plays and what's queued after it: play an entry, drag to reorder, remove, repeat, shuffle and clear. */
@Composable
fun QueueMenu(
    state: PlayerState,
    data: PlayerMenuData?,
    problem: String?,
    onRetry: () -> Unit,
    onClose: () -> Unit,
) {
    val signed = LocalSigned.current
    var saving by remember { mutableStateOf(false) }
    val repeat = state.repeat
    val repeatLabel = stringResource(
        when (repeat) {
            Repeat.OFF -> R.string.shell_queue_repeat_off
            Repeat.ALL -> R.string.shell_queue_repeat_all
            Repeat.ONE -> R.string.shell_queue_repeat_one
        },
    )
    val repeatIcon = if (repeat == Repeat.ONE) Icons.RepeatOne else Icons.Repeat
    val shuffleLabel = stringResource(
        if (state.shuffle) R.string.shell_queue_shuffle_on else R.string.shell_queue_shuffle_off,
    )
    val queue = state.queue
    val keys = remember(queue) {
        val seen = HashMap<String, Int>()
        queue.map { card ->
            val occurrence = seen.getOrDefault(card.id, 0)
            seen[card.id] = occurrence + 1
            "${card.id}#$occurrence"
        }
    }
    MenuSheet(stringResource(R.string.shell_queue), onClose, data, problem, onRetry) { _ ->
        item(key = "queue-repeat") {
            ListRow(
                repeatLabel,
                { signed.live.cycleRepeat() },
                icon = repeatIcon,
                chosen = repeat != Repeat.OFF,
            )
        }
        item(key = "queue-shuffle") {
            ListRow(
                shuffleLabel,
                { signed.live.toggleShuffle() },
                icon = Icons.Shuffle,
                chosen = state.shuffle,
            )
        }
        item(key = "queue-playing") {
            ListRow(
                state.item.title,
                null,
                icon = Icons.PlayArrow,
                line = stringResource(R.string.player_info_playing),
            )
        }
        if (queue.isEmpty()) {
            item(key = "queue-empty") { SheetMessage(stringResource(R.string.player_queue_empty)) }
        } else {
            items(count = queue.size, key = { "queue-${keys[it]}" }) { index ->
                val card = queue[index]
                QueueRow(
                    index = index,
                    identity = keys[index],
                    card = card,
                    canUp = index > 0,
                    canDown = index < queue.lastIndex,
                    onPlay = {
                        signed.live.player(PlayerCommand.QueueJump(index.toUInt()))
                        onClose()
                    },
                    onRemove = { signed.live.player(PlayerCommand.QueueRemove(index.toUInt())) },
                    onMove = { by -> signed.live.player(PlayerCommand.QueueMove(index.toUInt(), by)) },
                )
            }
            item(key = "queue-divider") { Hairline(Modifier.padding(vertical = 8.dp)) }
            item(key = "queue-save") {
                ListRow(stringResource(R.string.player_queue_save), { saving = true }, icon = Icons.PlaylistAdd)
            }
            item(key = "queue-clear") {
                ListRow(
                    stringResource(R.string.player_queue_clear),
                    { signed.live.player(PlayerCommand.QueueClear) },
                    icon = Icons.Delete,
                )
            }
        }
    }
    if (saving) SaveQueueSheet { saving = false }
}

@Composable
private fun QueueRow(
    index: Int,
    identity: String,
    card: Card,
    canUp: Boolean,
    canDown: Boolean,
    onPlay: () -> Unit,
    onRemove: () -> Unit,
    onMove: (Int) -> Unit,
) {
    val look = look
    val currentMove = rememberUpdatedState(onMove)
    val reorderLabel = stringResource(R.string.player_queue_reorder, card.title)
    val moveUpLabel = stringResource(R.string.widget_move_up)
    val moveDownLabel = stringResource(R.string.widget_move_down)
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                .weight(1f)
                .heightIn(min = 56.dp)
                .focusRing(Shapes.card)
                .clip(Shapes.card)
                .clickable(role = Role.Button, onClick = onPlay)
                .padding(horizontal = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("${index + 1}", color = look.inkMuted, style = Type.sm)
            Text(
                card.title,
                color = look.ink,
                style = Type.base,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Box(
            Modifier
                .size(48.dp)
                .clip(CircleShape)
                .semantics {
                    contentDescription = reorderLabel
                    customActions = listOfNotNull(
                        if (canUp) {
                            CustomAccessibilityAction(moveUpLabel) {
                                currentMove.value(-1)
                                true
                            }
                        } else {
                            null
                        },
                        if (canDown) {
                            CustomAccessibilityAction(moveDownLabel) {
                                currentMove.value(1)
                                true
                            }
                        } else {
                            null
                        },
                    )
                }
                .pointerInput(identity) {
                    val threshold = 56.dp.toPx()
                    var dragged = 0f
                    detectVerticalDragGestures(
                        onDragStart = { dragged = 0f },
                        onVerticalDrag = { _, by ->
                            dragged += by
                            while (dragged > threshold) {
                                dragged -= threshold
                                currentMove.value(1)
                            }
                            while (dragged < -threshold) {
                                dragged += threshold
                                currentMove.value(-1)
                            }
                        },
                    )
                },
            contentAlignment = Alignment.Center,
        ) {
            Icon(Icons.DragHandle, null, Modifier.size(24.dp), tint = look.inkMuted)
        }
        RoundButton(
            Icons.Delete,
            stringResource(R.string.shell_queue_remove),
            onRemove,
            frosted = false,
        )
    }
}
