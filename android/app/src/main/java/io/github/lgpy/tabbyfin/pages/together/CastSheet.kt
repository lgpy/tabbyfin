package io.github.lgpy.tabbyfin.pages.together

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.ui.focusRing
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.CastCommand
import io.github.lgpy.tabbyfin.bridge.CastDevice
import io.github.lgpy.tabbyfin.bridge.CastDeviceIcon
import io.github.lgpy.tabbyfin.bridge.CastNow
import io.github.lgpy.tabbyfin.bridge.LiveSession
import io.github.lgpy.tabbyfin.bridge.Together
import io.github.lgpy.tabbyfin.ui.BrandRoundButton
import io.github.lgpy.tabbyfin.ui.IconMessage
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Picture
import io.github.lgpy.tabbyfin.ui.QuietDangerButton
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Sheet
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.SubtleButton
import io.github.lgpy.tabbyfin.ui.TrackSlider
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import kotlin.math.roundToInt

/** The TVs found and the cast in progress, in the sheet that hangs from the cast button. */
@Composable
fun CastSheet(
    state: Together,
    act: (suspend LiveSession.() -> Unit) -> Unit,
    onClose: () -> Unit,
    onRemote: () -> Unit,
) {
    val look = look
    val cast = state.cast
    Sheet(null, onClose) {
        PanelHeading(
            stringResource(R.string.cast_panel_title),
            cast.status,
            stringResource(R.string.cast_panel_note),
        )
        Spacer(Modifier.height(8.dp))
        cast.now?.let { now ->
            CastNowCard(now, act, onRemote)
            Spacer(Modifier.height(8.dp))
        }
        if (cast.devices.isEmpty()) {
            IconMessage(Icons.Tv, stringResource(R.string.cast_looking))
        } else {
            Overline(stringResource(R.string.cast_section_network))
            Column(
                Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp)
                    .clip(Shapes.card)
                    .background(look.inset)
                    .border(1.dp, look.surfaceBorder, Shapes.card)
                    .padding(4.dp),
            ) {
                for (device in cast.devices) {
                    DeviceRow(device) {
                        if (!device.inUse) {
                            act { castStart(device.id) }
                            onClose()
                        }
                    }
                }
            }
        }
        if (cast.casting) {
            Spacer(Modifier.height(16.dp))
            Box(Modifier.fillMaxWidth().padding(horizontal = 16.dp)) {
                QuietDangerButton(
                    stringResource(R.string.cast_stop),
                    {
                        act { castStop() }
                        onClose()
                    },
                    Modifier.fillMaxWidth(),
                )
            }
            Spacer(Modifier.height(4.dp))
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                SubtleButton(stringResource(R.string.cast_disconnect_leave), {
                    act { castDisconnect() }
                    onClose()
                })
            }
        }
    }
}

@Composable
private fun DeviceRow(device: CastDevice, onClick: () -> Unit) {
    val look = look
    val icon = when (device.icon) {
        CastDeviceIcon.CONNECTED -> Icons.CastConnected
        CastDeviceIcon.GROUP -> Icons.SpeakerGroup
        CastDeviceIcon.TV -> Icons.Tv
    }
    val tint = if (device.icon == CastDeviceIcon.CONNECTED) look.brand else look.inkMuted
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .focusRing(Shapes.control)
            .clip(Shapes.control)
            .then(if (device.inUse) Modifier.background(look.insetHover) else Modifier)
            .then(
                if (device.inUse) {
                    Modifier
                } else {
                    Modifier.clickable(role = Role.Button, onClick = onClick)
                },
            )
            .semantics { contentDescription = device.label }
            .padding(horizontal = 12.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, null, Modifier.size(24.dp), tint = tint)
        Text(
            device.name,
            Modifier.weight(1f),
            style = Type.base,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        // A TV is often named after its model.
        if (!device.name.contains(device.detail, ignoreCase = true)) {
            Text(
                device.detail,
                color = look.inkMuted,
                style = Type.sm,
                maxLines = 1,
                textAlign = TextAlign.End,
            )
        }
    }
}

/** The card at the top of the panel while something casts: the item, its progress and the TV's controls. */
@Composable
private fun CastNowCard(
    now: CastNow,
    act: (suspend LiveSession.() -> Unit) -> Unit,
    onRemote: () -> Unit,
) {
    val look = look
    val position = rememberCastPosition(now)
    val duration = now.durationMs?.toLong()
    val fraction = if (duration != null && duration > 0) {
        (position.toFloat() / duration.toFloat()).coerceIn(0f, 1f)
    } else {
        0f
    }
    var volume by remember(now.volume) { mutableFloatStateOf(now.volume.toFloat()) }
    var sent by remember(now.volume) { mutableIntStateOf(now.volume.roundToInt()) }
    val muted = now.muted || volume <= 0f
    Column(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp)
            .focusRing(Shapes.card)
            .clip(Shapes.card)
            .background(look.inset)
            .clickable(role = Role.Button, onClick = onRemote)
            .semantics { contentDescription = now.barLabel }
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(
                Modifier
                    .size(width = 96.dp, height = 54.dp)
                    .clip(Shapes.card)
                    .background(look.insetHover),
            ) {
                Picture(now.thumbnail, Modifier.fillMaxSize(), now.blurHash)
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(
                    now.title,
                    style = Type.sm,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                val time = if (duration != null) {
                    "${timestamp(position)} / ${timestamp(duration)}"
                } else {
                    timestamp(position)
                }
                Text(time, color = look.inkMuted, style = Type.xs)
                if (duration != null && duration > 0) {
                    Box(
                        Modifier
                            .fillMaxWidth()
                            .height(4.dp)
                            .clip(CircleShape)
                            .background(look.track),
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
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            BrandRoundButton(
                if (now.paused) Icons.PlayArrow else Icons.Pause,
                stringResource(if (now.paused) R.string.cast_bar_play else R.string.cast_bar_pause),
                { act { castCommand(CastCommand.TogglePause) } },
                size = 40.dp,
                iconSize = 20.dp,
            )
            RoundButton(
                Icons.Replay10,
                stringResource(R.string.cast_back_10s),
                { act { castCommand(CastCommand.SeekBy(-10.0)) } },
                frosted = false,
                size = 36.dp,
                iconSize = 22.dp,
            )
            RoundButton(
                Icons.Forward10,
                stringResource(R.string.cast_forward_10s),
                { act { castCommand(CastCommand.SeekBy(10.0)) } },
                frosted = false,
                size = 36.dp,
                iconSize = 22.dp,
            )
            Icon(
                if (muted) Icons.VolumeOff else Icons.VolumeUp,
                null,
                Modifier.padding(start = 2.dp).size(20.dp),
                tint = look.inkMuted,
            )
            TrackSlider(
                fraction = volume / 100f,
                onChange = { value ->
                    volume = value * 100f
                    val rounded = volume.roundToInt()
                    if (rounded != sent) {
                        sent = rounded
                        act { castCommand(CastCommand.SetVolume(rounded.toDouble())) }
                    }
                },
                onFinish = { value ->
                    volume = value * 100f
                    val rounded = volume.roundToInt()
                    if (rounded != sent) {
                        sent = rounded
                        act { castCommand(CastCommand.SetVolume(rounded.toDouble())) }
                    }
                },
                modifier = Modifier.weight(1f),
                label = stringResource(R.string.cast_volume),
            )
            Text(
                volume.roundToInt().toString(),
                Modifier.width(32.dp),
                color = look.inkMuted,
                style = Type.sm,
                textAlign = TextAlign.End,
                maxLines = 1,
            )
        }
    }
}
