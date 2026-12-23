package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceIn
import androidx.compose.ui.unit.dp

/** From this many points across, pages lay out as on a tablet, as in `core::layout`. */
private const val WIDE = 600

/** Whether there's a tablet's room, or a phone's on its side: the tabs are in the bar, not in a dock. */
val wide: Boolean
    @Composable @ReadOnlyComposable get() = LocalConfiguration.current.screenWidthDp >= WIDE

/** How far a page keeps from its sides, which is clear of the camera's cutout too. */
val Side: Dp
    @Composable get() {
        val cutout = WindowInsets.displayCutout.asPaddingValues()
        val way = LocalLayoutDirection.current
        val clear = maxOf(cutout.calculateStartPadding(way), cutout.calculateEndPadding(way))
        return maxOf(if (tv) 48.dp else if (wide) 40.dp else 16.dp, clear)
    }

/** Between a row's cards: on a television there's a ring to fit in. */
val Gap: Dp
    @Composable @ReadOnlyComposable get() = if (tv) 20.dp else 12.dp

/** How wide a shelf's card is. */
@Composable
@ReadOnlyComposable
fun cardWidth(landscape: Boolean): Dp = when {
    landscape -> if (wide) 264.dp else 220.dp
    else -> if (wide) 144.dp else 112.dp
}

/** The least width of a poster in a grid, which has as many across as fit. */
val posterMin: Dp
    @Composable @ReadOnlyComposable get() = if (wide) 136.dp else 100.dp

/** How tall the picture at a page's top is: most of a tablet, and never all of a phone on its side. */
val heroHeight: Dp
    @Composable @ReadOnlyComposable get() =
        if (wide) (LocalConfiguration.current.screenHeightDp * 0.62f).dp.coerceIn(260.dp, 520.dp) else 300.dp
