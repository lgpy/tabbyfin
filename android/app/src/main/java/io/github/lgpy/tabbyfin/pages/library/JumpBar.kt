package io.github.lgpy.tabbyfin.pages.library

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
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
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import kotlin.math.abs
import kotlin.math.roundToInt

/** The alphabet jump bar's 16-point letters in the page's right margin and its wider touch strip. */
internal val LETTERS_ROOM = 16.dp
internal val JUMP_TOUCH_WIDTH = 32.dp
private const val LETTERS = "#ABCDEFGHIJKLMNOPQRSTUVWXYZ"

/**
 * The alphabet jump bar: a tap jumps to a letter, and dragging down the bar scrubs through them
 * with the letter under the finger in a brand bubble beside it.
 */
@Composable
internal fun JumpBar(
    current: Char?,
    onJump: (Char) -> Unit,
    modifier: Modifier = Modifier,
) {
    val look = look
    val density = LocalDensity.current
    var scrub by remember { mutableStateOf<Char?>(null) }
    var scrubY by remember { mutableStateOf(0.dp) }
    val jump by rememberUpdatedState(onJump)
    BoxWithConstraints(modifier) {
        val line = 12.dp
        val count = LETTERS.length
        val gap = ((maxHeight - line * count) / (count - 1)).coerceIn(0.dp, 16.dp)
        val pitch = line + gap
        val pitchPx = with(density) { pitch.toPx() }
        val linePx = with(density) { line.toPx() }
        val height = maxHeight
        val bubble = 56.dp
        Column(Modifier.align(Alignment.TopEnd).width(LETTERS_ROOM).fillMaxHeight()) {
            LETTERS.forEachIndexed { index, letter ->
                val isCurrent = current == letter
                val label = stringResource(R.string.library_jump_to, letter.toString())
                Box(
                    Modifier
                        .fillMaxWidth()
                        .height(line)
                        .semantics(mergeDescendants = true) {
                            contentDescription = label
                            selected = isCurrent
                            role = Role.Button
                            onClick(label = label) {
                                jump(letter)
                                true
                            }
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(letter.toString(), color = if (isCurrent) look.brand else look.inkMuted, style = Type.xs)
                }
                if (index < count - 1) Spacer(Modifier.height(gap))
            }
        }
        Box(
            Modifier
                .matchParentSize()
                .pointerInput(pitchPx, linePx, height) {
                    val touchSlop = viewConfiguration.touchSlop
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        fun letterAt(y: Float): Char {
                            val index = ((y - linePx / 2f) / pitchPx).roundToInt().coerceIn(0, count - 1)
                            return LETTERS[index]
                        }
                        var dragging = false
                        var dragged: Char? = null
                        try {
                            while (true) {
                                val event = awaitPointerEvent()
                                val change = event.changes.firstOrNull { it.id == down.id } ?: break
                                val position = change.position
                                if (!change.pressed) {
                                    if (!dragging) {
                                        jump(letterAt(down.position.y))
                                    }
                                    if (dragging) change.consume()
                                    break
                                }
                                if (!dragging) {
                                    val dx = abs(position.x - down.position.x)
                                    val dy = abs(position.y - down.position.y)
                                    if (dx > touchSlop || dy > touchSlop) dragging = true
                                }
                                if (dragging) {
                                    val letter = letterAt(position.y)
                                    scrubY = with(density) { position.y.toDp() }
                                    if (letter != dragged) {
                                        dragged = letter
                                        scrub = letter
                                        jump(letter)
                                    }
                                    change.consume()
                                }
                            }
                        } finally {
                            scrub = null
                        }
                    }
                },
        )
        scrub?.let { letter ->
            val top = (scrubY - bubble / 2).coerceIn(0.dp, (height - bubble).coerceAtLeast(0.dp))
            Box(
                Modifier
                    .offset(x = -64.dp, y = top)
                    .size(bubble)
                    .clip(CircleShape)
                    .background(look.brand),
                contentAlignment = Alignment.Center,
            ) {
                Text(letter.toString(), color = look.brandForeground, style = Type.xxl)
            }
        }
    }
}
