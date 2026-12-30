package io.github.lgpy.tabbyfin.ui

import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.State
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.constrainWidth
import androidx.compose.ui.unit.constrainHeight

/** How long things take to move, in milliseconds, and how: a page writes neither of its own. */
object Motion {
    /** What comes, goes or answers a press: most of the way at once, then it settles. */
    val EaseOut = CubicBezierEasing(0.23f, 1f, 0.32f, 1f)

    /** The player's controls, and the ring's growth under a remote. */
    const val QUICK = 150

    /** The bars sliding with the scroll, and a television's menu. */
    const val SLIDE = 200

    /** A notice: the eyes are elsewhere as it arrives. */
    const val NOTICE = 400

    /** A dealt card finding its place in the fan. */
    const val CARD = 320

    /** One picture turning into another by itself. The desktop's is the same (core's `CROSSFADE`). */
    const val CROSSFADE = 400

    /** Words giving way to others: the old ones are gone before the new come. */
    const val WORDS_OUT = 120
    const val WORDS_IN = 260
}

/** This, or nothing with animations off. */
@Composable
@ReadOnlyComposable
fun EnterTransition.unlessStill(): EnterTransition = if (look.still) EnterTransition.None else this

/** This, or nothing with animations off. */
@Composable
@ReadOnlyComposable
fun ExitTransition.unlessStill(): ExitTransition = if (look.still) ExitTransition.None else this

/** As wide as [width] is by now. Only the layout follows it: what's inside isn't composed again at every frame. */
fun Modifier.movingWidth(width: State<Dp>): Modifier = layout { measurable, constraints ->
    val now = constraints.constrainWidth(width.value.roundToPx())
    val placed = measurable.measure(constraints.copy(minWidth = now, maxWidth = now))
    layout(placed.width, placed.height) { placed.place(0, 0) }
}

/** [movingWidth], for a height. */
fun Modifier.movingHeight(height: State<Dp>): Modifier = layout { measurable, constraints ->
    val now = constraints.constrainHeight(height.value.roundToPx())
    val placed = measurable.measure(constraints.copy(minHeight = now, maxHeight = now))
    layout(placed.width, placed.height) { placed.place(0, 0) }
}
