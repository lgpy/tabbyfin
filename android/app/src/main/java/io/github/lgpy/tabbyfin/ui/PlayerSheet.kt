package io.github.lgpy.tabbyfin.ui

import androidx.core.view.WindowInsetsControllerCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowCompat
import androidx.compose.ui.window.DialogWindowProvider
import androidx.compose.ui.platform.LocalView
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** What plays is under the sheet, with the system's bars hidden. */
val LocalWatching = staticCompositionLocalOf { false }

/**
 * The player's sheet over the video: the app's sheet look, at most 480 dp wide so it stays usable
 * in landscape, with a lazy list of rows that scrolls on a short screen. Compose it while it's
 * open.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PlayerSheet(title: String, onClose: () -> Unit, content: LazyListScope.() -> Unit) {
    val look = look
    if (tv) return SideList(title, onClose, content)
    ModalBottomSheet(
        onDismissRequest = onClose,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        sheetMaxWidth = 480.dp,
        shape = Shapes.sheet,
        containerColor = look.surface,
        contentColor = look.ink,
        scrimColor = look.scrim,
        dragHandle = {
            Box(
                Modifier
                    .padding(top = 10.dp, bottom = 6.dp)
                    .size(32.dp, 4.dp)
                    .clip(CircleShape)
                    .background(look.inkMuted.copy(alpha = 0.5f)),
            )
        },
    ) {
        val view = LocalView.current
        val watching = LocalWatching.current
        DisposableEffect(view, watching) {
            // It's a window of its own, and would bring the bars back.
            val window = (view.parent as? DialogWindowProvider)?.window
            if (watching && window != null) {
                WindowCompat.getInsetsController(window, view).apply {
                    systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                    hide(WindowInsetsCompat.Type.systemBars())
                }
            }
            onDispose {}
        }
        // The sheet is a window of its own, which has the look again.
        Themed(look) {
            LazyColumn(
                Modifier.fillMaxWidth(),
                contentPadding = PaddingValues(start = 8.dp, end = 8.dp, bottom = 8.dp),
            ) {
                item(key = "title") {
                    Text(
                        title,
                        Modifier.padding(horizontal = 16.dp, vertical = 8.dp).semantics { heading() },
                        style = Type.lg,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                content()
            }
        }
    }
}
