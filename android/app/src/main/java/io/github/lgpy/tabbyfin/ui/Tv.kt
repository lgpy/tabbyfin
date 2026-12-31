package io.github.lgpy.tabbyfin.ui

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalFocusManager
import android.app.UiModeManager
import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.provider.Settings
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.IndicationNodeFactory
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.BringIntoViewSpec
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.node.DelegatableNode
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.zIndex
import kotlinx.coroutines.delay

/** Whether this is a television, which a remote drives: `tv`. */
val LocalTv = staticCompositionLocalOf { false }
val tv: Boolean
    @Composable @ReadOnlyComposable get() = LocalTv.current

/** In a panel the row that's chosen is where the remote starts. */
val LocalStartsOnChosen = staticCompositionLocalOf { false }

fun isTv(context: Context): Boolean {
    val mode = context.getSystemService(UiModeManager::class.java)?.currentModeType
    if (mode == Configuration.UI_MODE_TYPE_TELEVISION) return true
    if (context.packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK)) return true
    // `adb shell settings put global tabbyfin_tv 1` has a debug build pretend, on any device.
    val debug = context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
    return debug && Settings.Global.getInt(context.contentResolver, "tabbyfin_tv", 0) == 1
}

/** Whether the remote is on something, for a ring that isn't drawn around what's pressed. */
@Stable
class Focus {
    var on by mutableStateOf(false)
}

fun Modifier.watches(focus: Focus): Modifier = onFocusChanged { focus.on = it.hasFocus }

/** The ring around what the remote is on, outside its [shape]. A card [grows] a little too. */
@Composable
fun Modifier.ring(focus: Focus, shape: Shape, grows: Boolean = false): Modifier {
    if (!tv) return this
    val still = look.still
    val ink = look.ink
    val size by animateFloatAsState(
        if (focus.on && grows) 1.06f else 1f,
        tween(if (still) 0 else Motion.QUICK, easing = Motion.EaseOut),
        label = "ring",
    )
    return zIndex(if (focus.on) 1f else 0f)
        .graphicsLayer {
            scaleX = size
            scaleY = size
        }
        .drawWithContent {
            drawContent()
            if (focus.on) {
                val gap = 4.dp.toPx()
                val outline = shape.createOutline(
                    Size(this.size.width + gap * 2, this.size.height + gap * 2),
                    layoutDirection,
                    this,
                )
                translate(-gap, -gap) { drawOutline(outline, ink, style = Stroke(3.dp.toPx())) }
            }
        }
}

/** [ring] for what's pressed itself: put it before the clip. On a phone it does nothing. */
@Composable
fun Modifier.focusRing(shape: Shape, grows: Boolean = false): Modifier {
    if (!tv) return this
    val focus = remember { Focus() }
    return watches(focus).ring(focus, shape, grows)
}

/**
 * Keeps the remote on something in here while [active]: on what [first] is on, if it can be, or
 * the first thing there is. Pages load, and what was focused goes away; the remote would then have
 * nothing to move from.
 */
@Composable
fun Modifier.holdsFocus(active: Boolean = true, first: FocusRequester? = null): Modifier {
    if (!tv) return this
    val group = remember { FocusRequester() }
    val focus = remember { Focus() }
    LaunchedEffect(active, first) {
        while (active) {
            if (!focus.on) {
                if (first != null) runCatching { first.requestFocus() }
                if (!focus.on) runCatching { group.requestFocus() }
            }
            delay(120)
        }
    }
    return watches(focus).focusRequester(group).focusGroup()
}

/**
 * For a text field: a remote's arrows go through it as through anything else, and OK opens the
 * keyboard. [empty] is whether there's nothing in it to move the caret along.
 */
@Composable
fun Modifier.remoteField(empty: Boolean): Modifier {
    if (!tv) return this
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    return onPreviewKeyEvent { event ->
        if (event.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
        when (event.key) {
            Key.DirectionUp -> focus.moveFocus(FocusDirection.Up)
            Key.DirectionDown -> focus.moveFocus(FocusDirection.Down)
            Key.DirectionLeft -> empty && focus.moveFocus(FocusDirection.Left)
            Key.DirectionRight -> empty && focus.moveFocus(FocusDirection.Right)
            Key.DirectionCenter -> {
                keyboard?.show()
                true
            }
            else -> false
        }
    }
}

/** What a press looks like on a television: nothing, for the ring says where the remote is. */
object NoIndication : IndicationNodeFactory {
    override fun create(interactionSource: InteractionSource): DelegatableNode = object : Modifier.Node() {}

    override fun hashCode(): Int = -1

    override fun equals(other: Any?): Boolean = other === this
}

/** Where a page scrolls to for what the remote is on: a third of the way in, so what's before it shows. */
@OptIn(ExperimentalFoundationApi::class)
object TvScroll : BringIntoViewSpec {
    override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float): Float {
        val wanted = containerSize * 0.3f
        val leading = if (size > containerSize - wanted) (containerSize - size).coerceAtLeast(0f) else wanted
        return offset - leading
    }
}

/** What a [Sheet] is on a television: a panel at the side, with the page or the film still in view. */
@Composable
fun SidePanel(onClose: () -> Unit, content: @Composable BoxScope.() -> Unit) {
    val look = look
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Themed(look) {
            androidx.compose.runtime.CompositionLocalProvider(LocalStartsOnChosen provides true) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterEnd) {
                    Box(
                        Modifier
                            .padding(27.dp)
                            .width(340.dp)
                            .fillMaxHeight()
                            .clip(Shapes.panel)
                            .background(look.surface)
                            .border(1.dp, look.surfaceBorder, Shapes.panel)
                            .holdsFocus()
                            .padding(vertical = 12.dp),
                        content = content,
                    )
                }
            }
        }
    }
}

/** Lets a picture run out into the page at its start and its end. */
fun Modifier.runsOut(): Modifier = graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
    .drawWithContent {
        drawContent()
        drawRect(
            Brush.horizontalGradient(0f to Color.Transparent, 0.2f to Color.Black.copy(alpha = 0.2f), 0.6f to Color.Black),
            blendMode = BlendMode.DstIn,
        )
        drawRect(Brush.verticalGradient(0.45f to Color.Black, 1f to Color.Transparent), blendMode = BlendMode.DstIn)
    }

/** Lets a picture fade out over its last [length], so it ends in whatever the page has there. */
fun Modifier.fadesOut(length: Dp): Modifier = graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
    .drawWithContent {
        drawContent()
        drawRect(
            Brush.verticalGradient(listOf(Color.Black, Color.Transparent), size.height - length.toPx(), size.height),
            blendMode = BlendMode.DstIn,
        )
    }

/** Lets a row that scrolls sideways fade out over its last [length], rather than be cut off. */
fun Modifier.fadesAside(length: Dp): Modifier = graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
    .drawWithContent {
        drawContent()
        drawRect(
            Brush.horizontalGradient(listOf(Color.Black, Color.Transparent), size.width - length.toPx(), size.width),
            blendMode = BlendMode.DstIn,
        )
    }

/** [SidePanel] with a list that may be long. */
@Composable
fun SideList(title: String?, onClose: () -> Unit, rows: LazyListScope.() -> Unit) {
    SidePanel(onClose) {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(horizontal = 16.dp, vertical = 6.dp)) {
            if (title != null) item(key = "title") { PanelTitle(title) }
            rows()
        }
    }
}
