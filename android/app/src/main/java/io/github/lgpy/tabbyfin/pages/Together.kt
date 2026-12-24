package io.github.lgpy.tabbyfin.pages

import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.unit.Dp
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.CastCommand
import io.github.lgpy.tabbyfin.pages.together.CastRemote
import io.github.lgpy.tabbyfin.pages.together.CastSheet
import io.github.lgpy.tabbyfin.pages.together.SyncPlaySheet
import io.github.lgpy.tabbyfin.pages.together.rememberCastPosition
import io.github.lgpy.tabbyfin.ui.Confirm
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Picture
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.watch

private sealed interface SyncAction {
    data class Join(val id: String) : SyncAction
    data object NewGroup : SyncAction
}

/** Opens the list of devices to cast to. Not there while there's none and nothing is cast. */
@Composable
fun CastButton(size: Dp = 40.dp, shape: Shape = CircleShape) {
    val signed = LocalSigned.current
    val state = watch(signed.together) { together() } ?: return
    if (!state.cast.visible) return
    val act = rememberDo()
    var open by remember { mutableStateOf(false) }
    var remote by remember { mutableStateOf(false) }
    RoundButton(
        if (state.cast.casting) Icons.CastConnected else Icons.Cast,
        state.cast.label,
        { open = true },
        size = size,
        shape = shape,
        enabled = state.cast.enabled,
        on = if (state.cast.casting) true else null,
    )
    if (open) {
        CastSheet(
            state,
            act,
            onClose = { open = false },
            onRemote = {
                open = false
                remote = true
            },
        )
    }
    if (remote) CastRemote(state, act, { remote = false })
}

/** Opens the groups to watch with. */
@Composable
fun SyncPlayButton(
    size: Dp = 40.dp,
    shape: Shape = CircleShape,
    /** Only while in a group, for a page that offers no way to watch. */
    joined: Boolean = false,
) {
    val signed = LocalSigned.current
    val state = watch(signed.together) { together() } ?: return
    if (!state.online || (joined && !state.syncplay.inGroup)) return
    var open by remember { mutableStateOf(false) }
    RoundButton(
        Icons.Groups,
        stringResource(R.string.shell_syncplay),
        { open = true },
        size = size,
        shape = shape,
        on = if (state.syncplay.inGroup) true else null,
    )
    if (open) SyncPlayGroups { open = false }
}

/** The groups to watch with, and the question whether to stop a cast for one. */
@Composable
fun SyncPlayGroups(onClose: () -> Unit) {
    val signed = LocalSigned.current
    val state = watch(signed.together) { together() } ?: return
    val act = rememberDo()
    var pending by remember { mutableStateOf<SyncAction?>(null) }
    if (pending == null) {
        SyncPlaySheet(
            state.syncplay,
            act,
            onClose = onClose,
            onJoin = { id ->
                if (state.cast.casting) {
                    pending = SyncAction.Join(id)
                } else {
                    onClose()
                    act { syncplayJoin(id) }
                }
            },
            onNewGroup = {
                if (state.cast.casting) {
                    pending = SyncAction.NewGroup
                } else {
                    onClose()
                    act { syncplayNewGroup() }
                }
            },
        )
    }
    pending?.let { action ->
        val device = state.cast.deviceName.orEmpty()
        Confirm(
            title = stringResource(
                if (action is SyncAction.Join) R.string.cast_stop_join_title else R.string.cast_stop_create_title,
            ),
            words = stringResource(R.string.cast_stop_note, device),
            action = stringResource(R.string.cast_stop),
            onConfirm = {
                onClose()
                when (action) {
                    is SyncAction.Join -> act { syncplayJoin(action.id) }
                    SyncAction.NewGroup -> act { syncplayNewGroup() }
                }
            },
            onClose = onClose,
            cancel = stringResource(R.string.widget_cancel),
        )
    }
}

/** What's cast now, over the dock. Not there when nothing is. */
@Composable
fun CastBar() {
    val signed = LocalSigned.current
    val state = watch(signed.together) { together() } ?: return
    val now = state.cast.now ?: return
    val act = rememberDo()
    var remote by remember { mutableStateOf(false) }
    val look = look
    val position = rememberCastPosition(now)
    val duration = now.durationMs?.toLong()
    val fraction = if (duration != null && duration > 0) {
        (position.toFloat() / duration.toFloat()).coerceIn(0f, 1f)
    } else {
        0f
    }
    Box(Modifier.fillMaxWidth().padding(start = 8.dp, end = 8.dp, bottom = 8.dp)) {
        Box(
            Modifier
                .fillMaxWidth()
                .height(64.dp)
                .shadow(12.dp, Shapes.control)
                .clip(Shapes.control)
                .background(look.surface)
                .border(
                    1.dp,
                    if (look.dark) look.surfaceBorder else look.brand.copy(alpha = 0.45f),
                    Shapes.control,
                ),
        ) {
            Row(
                Modifier
                    .fillMaxSize()
                    .clickable(role = Role.Button) { remote = true }
                    .semantics { contentDescription = now.barLabel }
                    .padding(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(
                    Modifier
                        .height(44.dp)
                        .aspectRatio(16f / 9f)
                        .clip(Shapes.card)
                        .background(look.insetHover),
                ) {
                    Picture(now.thumbnail, Modifier.fillMaxSize(), now.blurHash)
                }
                Column(
                    Modifier.weight(1f).padding(start = 12.dp),
                    verticalArrangement = Arrangement.Center,
                ) {
                    Text(
                        now.title,
                        style = Type.sm,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Icon(Icons.CastConnected, null, Modifier.size(14.dp), tint = look.brand)
                        Text(
                            now.place,
                            color = look.inkMuted,
                            style = Type.xs,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                RoundButton(
                    if (now.paused) Icons.PlayArrow else Icons.Pause,
                    stringResource(if (now.paused) R.string.cast_bar_play else R.string.cast_bar_pause),
                    { act { castCommand(CastCommand.TogglePause) } },
                    frosted = false,
                    size = 40.dp,
                    iconSize = 24.dp,
                )
            }
            if (duration != null && duration > 0) {
                Box(
                    Modifier
                        .align(Alignment.BottomCenter)
                        .fillMaxWidth()
                        .padding(start = 12.dp, end = 12.dp, bottom = 1.dp)
                        .height(3.dp)
                        .clip(CircleShape)
                        .background(look.inset),
                ) {
                    if (fraction > 0f) {
                        Box(
                            Modifier
                                .fillMaxWidth(fraction)
                                .fillMaxHeight()
                                .background(look.brand),
                        )
                    }
                }
            }
        }
    }
    if (remote) CastRemote(state, act, { remote = false })
}
