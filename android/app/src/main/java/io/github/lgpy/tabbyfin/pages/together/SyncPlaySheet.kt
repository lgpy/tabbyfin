package io.github.lgpy.tabbyfin.pages.together

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.LiveSession
import io.github.lgpy.tabbyfin.bridge.QueueEntry
import io.github.lgpy.tabbyfin.bridge.QueueRepeat
import io.github.lgpy.tabbyfin.bridge.SyncPlayState
import io.github.lgpy.tabbyfin.ui.AvatarRow
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.IconMessage
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.Notice
import io.github.lgpy.tabbyfin.ui.PersonRow
import io.github.lgpy.tabbyfin.ui.QuietDangerButton
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Sheet
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look

/** The server's SyncPlay groups to join, or the group this session is in with its queue. */
@Composable
fun SyncPlaySheet(
    state: SyncPlayState,
    act: (suspend LiveSession.() -> Unit) -> Unit,
    onClose: () -> Unit,
    onJoin: (String) -> Unit,
    onNewGroup: () -> Unit,
) {
    val look = look
    LaunchedEffect(Unit) { act { syncplayRefreshGroups() } }
    Sheet(null, onClose) {
        val group = state.group
        if (group != null) {
            PanelHeading(group.title, group.status, stringResource(R.string.shell_syncplay_anything))
            Spacer(Modifier.height(16.dp))
            Overline(group.membersTitle)
            for (member in group.members) {
                PersonRow(member.name, member.aside)
            }
            group.queue?.let { queue ->
                Spacer(Modifier.height(16.dp))
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        stringResource(R.string.shell_queue).uppercase(),
                        Modifier.weight(1f),
                        color = look.inkMuted,
                        style = Type.xs,
                        fontWeight = FontWeight.SemiBold,
                    )
                    RoundButton(
                        Icons.Shuffle,
                        queue.shuffleLabel,
                        { act { syncplayToggleShuffle() } },
                        frosted = false,
                        size = 30.dp,
                        iconSize = 18.dp,
                        on = if (queue.shuffle) true else null,
                    )
                    RoundButton(
                        if (queue.repeat == QueueRepeat.ONE) Icons.RepeatOne else Icons.Repeat,
                        queue.repeatLabel,
                        { act { syncplayCycleRepeat() } },
                        frosted = false,
                        size = 30.dp,
                        iconSize = 18.dp,
                        on = if (queue.repeat != QueueRepeat.OFF) true else null,
                    )
                }
                Spacer(Modifier.height(8.dp))
                Column(
                    Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp)
                        .clip(Shapes.card)
                        .background(look.inset)
                        .border(1.dp, look.surfaceBorder, Shapes.card)
                        .padding(4.dp),
                ) {
                    LazyColumn(Modifier.fillMaxWidth().heightIn(max = 320.dp)) {
                        itemsIndexed(queue.entries, key = { _, entry -> entry.id }) { index, entry ->
                            QueueRow(
                                index,
                                entry,
                                act,
                                onPlay = {
                                    onClose()
                                    act { syncplayPlayEntry(entry.id) }
                                },
                            )
                        }
                    }
                }
            }
            Spacer(Modifier.height(16.dp))
            Box(Modifier.fillMaxWidth().padding(horizontal = 16.dp)) {
                QuietDangerButton(
                    stringResource(R.string.shell_syncplay_leave),
                    {
                        onClose()
                        act { syncplayLeave() }
                    },
                    Modifier.fillMaxWidth(),
                )
            }
        } else {
            PanelHeading(
                stringResource(R.string.shell_syncplay_title),
                null,
                stringResource(R.string.shell_syncplay_description),
            )
            Spacer(Modifier.height(16.dp))
            val groupsError = state.groupsError
            if (groupsError != null) {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Notice(groupsError, modifier = Modifier.weight(1f))
                    Button(
                        stringResource(R.string.widget_retry),
                        { act { syncplayRefreshGroups() } },
                        kind = Kind.Quiet,
                    )
                }
            } else if (state.groups.isEmpty()) {
                IconMessage(Icons.Groups, stringResource(R.string.shell_syncplay_empty))
            } else {
                Overline(stringResource(R.string.shell_syncplay_join_section))
            }
            if (state.groups.isNotEmpty()) {
                for (group in state.groups) {
                    AvatarRow(
                        group.avatars,
                        group.name,
                        group.subtitle,
                        group.label,
                        onClick = { onJoin(group.id) },
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
                        status = toneColor(group.status.tone),
                        action = stringResource(R.string.shell_syncplay_join),
                    )
                }
            }
            Spacer(Modifier.height(16.dp))
            Box(Modifier.fillMaxWidth().padding(horizontal = 16.dp)) {
                Button(
                    stringResource(R.string.shell_syncplay_new_group),
                    onNewGroup,
                    Modifier.fillMaxWidth(),
                    kind = if (state.groups.isEmpty()) Kind.Main else Kind.Quiet,
                )
            }
        }
    }
}

@Composable
private fun QueueRow(
    index: Int,
    entry: QueueEntry,
    act: (suspend LiveSession.() -> Unit) -> Unit,
    onPlay: () -> Unit,
) {
    val look = look
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp).clip(Shapes.control),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                .weight(1f)
                .heightIn(min = 48.dp)
                .clickable(role = Role.Button, onClick = onPlay)
                .semantics { contentDescription = entry.label }
                .padding(start = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.width(36.dp), contentAlignment = Alignment.Center) {
                if (entry.playing) {
                    Icon(Icons.PlayArrow, null, Modifier.size(20.dp), tint = look.brand)
                } else {
                    Text((index + 1).toString(), style = Type.xs, color = look.inkMuted)
                }
            }
            Text(
                entry.name,
                Modifier.weight(1f),
                style = Type.sm,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        RoundButton(
            Icons.ArrowUpward,
            stringResource(R.string.widget_move_up),
            { act { syncplayMoveEntry(entry.id, -1) } },
            frosted = false,
            size = 30.dp,
            iconSize = 18.dp,
            enabled = entry.canUp,
        )
        RoundButton(
            Icons.ArrowDownward,
            stringResource(R.string.widget_move_down),
            { act { syncplayMoveEntry(entry.id, 1) } },
            frosted = false,
            size = 30.dp,
            iconSize = 18.dp,
            enabled = entry.canDown,
        )
        RoundButton(
            Icons.Close,
            stringResource(R.string.shell_queue_remove),
            { act { syncplayRemoveEntry(entry.id) } },
            frosted = false,
            size = 30.dp,
            iconSize = 18.dp,
        )
    }
}
