package io.github.lgpy.tabbyfin.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.Signed
import io.github.lgpy.tabbyfin.TopRoom
import io.github.lgpy.tabbyfin.bridge.NoticeDoes
import io.github.lgpy.tabbyfin.bridge.NoticeKind
import io.github.lgpy.tabbyfin.bridge.SessionEvent
import kotlinx.coroutines.delay

/** How long a notice stays, and one with something to press. */
private const val SHOWN = 4_000L
private const val SHOWN_ACTION = 8_000L

/** What the session says in passing, over the page: one at a time, a new one in place of the last. */
@Composable
fun Notices(signed: Signed, onDownloads: () -> Unit) {
    val look = look
    val links = LocalUriHandler.current
    var notice by remember { mutableStateOf<SessionEvent.Notice?>(null) }
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(signed) {
        signed.notices.collect {
            notice = it
            shown = true
        }
    }
    LaunchedEffect(notice, shown) {
        if (shown) {
            delay(if (notice?.action != null) SHOWN_ACTION else SHOWN)
            shown = false
        }
    }
    Box(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing).padding(top = TopRoom)) {
        AnimatedVisibility(
            shown,
            Modifier.align(Alignment.TopCenter),
            enter = (slideInVertically(tween(Motion.NOTICE, easing = Motion.EaseOut)) { -it } + fadeIn(tween(Motion.NOTICE, easing = Motion.EaseOut))).unlessStill(),
            exit = (slideOutVertically(tween(Motion.SLIDE, easing = Motion.EaseOut)) { -it } + fadeOut(tween(Motion.SLIDE, easing = Motion.EaseOut))).unlessStill(),
        ) {
            val said = notice ?: return@AnimatedVisibility
            Row(
                Modifier
                    .padding(12.dp)
                    .widthIn(max = 480.dp)
                    .clip(Shapes.control)
                    .background(look.surface)
                    .border(1.dp, look.surfaceBorder, Shapes.control)
                    .clickable { shown = false }
                    .padding(horizontal = 16.dp, vertical = 12.dp)
                    .semantics { liveRegion = LiveRegionMode.Polite },
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val (icon, tint) = when (said.kind) {
                    NoticeKind.INFO -> Icons.Info to look.brand
                    NoticeKind.SUCCESS -> Icons.CheckCircle to look.success
                    NoticeKind.ERROR -> Icons.Error to look.danger
                }
                Icon(icon, null, Modifier.size(22.dp), tint = tint)
                Column(Modifier.weight(1f, fill = false)) {
                    said.title?.let { Text(it, style = Type.sm, fontWeight = FontWeight.SemiBold) }
                    Text(said.text, style = Type.sm)
                }
                said.action?.let { action ->
                    Text(
                        action.label,
                        Modifier.clip(Shapes.control).clickable(role = Role.Button) {
                            shown = false
                            when (val does = action.does) {
                                is NoticeDoes.OpenUrl -> links.openUri(does.url)
                                NoticeDoes.OpenDownloads -> onDownloads()
                                is NoticeDoes.RestoreResume -> signed.live.restoreResume(does.itemId, does.name, does.positionTicks)
                            }
                        }.padding(8.dp),
                        color = look.brand,
                        style = Type.sm,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }
        }
    }
}
