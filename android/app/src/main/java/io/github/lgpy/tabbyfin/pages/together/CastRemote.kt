package io.github.lgpy.tabbyfin.pages.together

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.CastCommand
import io.github.lgpy.tabbyfin.bridge.CastNow
import io.github.lgpy.tabbyfin.bridge.LiveSession
import io.github.lgpy.tabbyfin.bridge.SeekIcon
import io.github.lgpy.tabbyfin.bridge.Together
import io.github.lgpy.tabbyfin.ui.BrandRoundButton
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.Picture
import io.github.lgpy.tabbyfin.ui.QuietDangerButton
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Shapes
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.ui.Spinner
import io.github.lgpy.tabbyfin.ui.Themed
import io.github.lgpy.tabbyfin.ui.TrackSlider
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import kotlin.math.roundToInt

private sealed interface Picker {
    data object Audio : Picker
    data object Subtitles : Picker
    data object Chapters : Picker
    data object Versions : Picker
}

private data class PickerEntry(
    val key: String,
    val label: String,
    val value: String?,
    val chosen: Boolean,
    val onPick: () -> Unit,
)

/**
 * The full remote for what casts: the picture, the TV's name, seeking, transport, its volume,
 * tracks, chapters, versions and Stop casting. Back closes it while the cast keeps going.
 */
@Composable
fun CastRemote(state: Together, act: (suspend LiveSession.() -> Unit) -> Unit, onClose: () -> Unit) {
    val now = state.cast.now
    LaunchedEffect(now) {
        if (now == null) onClose()
    }
    if (now == null) return
    val look = look
    var picker by remember(now.title) { mutableStateOf<Picker?>(null) }
    Dialog(
        onDismissRequest = onClose,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Themed(look) {
            Box(Modifier.fillMaxSize().background(look.backdrop)) {
                Column(
                    Modifier
                        .fillMaxSize()
                        .windowInsetsPadding(WindowInsets.safeDrawing)
                        .verticalScroll(rememberScrollState())
                        .padding(horizontal = Side, vertical = 12.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Column(
                        Modifier.widthIn(max = 560.dp).fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        RemoteTop(now, onClose)
                        Backdrop(now)
                        Column(Modifier.padding(horizontal = 4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Text(now.title, style = Type.xl, fontWeight = FontWeight.SemiBold)
                            if (now.meta.isNotBlank()) {
                                Text(now.meta, color = look.inkMuted, style = Type.sm)
                            }
                        }
                        val duration = now.durationMs?.toLong()
                        if (duration != null && duration > 0) SeekControl(now, duration, act)
                        Transport(now, act)
                        VolumeControl(now, act)
                        TrackRows(now) { picker = it }
                        Spacer(Modifier.height(4.dp))
                        QuietDangerButton(
                            stringResource(R.string.cast_stop),
                            { act { castStop() } },
                            Modifier.fillMaxWidth(),
                        )
                    }
                }
                picker?.let { PickerDialog(it, now, act) { picker = null } }
            }
        }
    }
}

@Composable
private fun RemoteTop(now: CastNow, onClose: () -> Unit) {
    val look = look
    Box(Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
        RoundButton(
            Icons.ExpandMore,
            stringResource(R.string.player_close),
            onClose,
            Modifier.align(Alignment.CenterStart),
            size = 44.dp,
            iconSize = 28.dp,
            frosted = false,
        )
        Row(
            Modifier
                .align(Alignment.Center)
                .widthIn(max = 260.dp)
                .clip(CircleShape)
                .background(look.surface)
                .border(1.dp, look.surfaceBorder, CircleShape)
                .padding(horizontal = 16.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.CastConnected, null, Modifier.size(18.dp), tint = look.brand)
            Text(now.deviceText, style = Type.sm, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun Backdrop(now: CastNow) {
    val look = look
    Box(
        Modifier
            .fillMaxWidth()
            .aspectRatio(16f / 9f)
            .clip(Shapes.panel)
            .background(look.insetHover),
    ) {
        Picture(now.backdrop ?: now.thumbnail, Modifier.fillMaxSize(), now.blurHash)
        if (now.backdrop == null && now.thumbnail == null) {
            Icon(Icons.Tv, null, Modifier.align(Alignment.Center).size(48.dp), tint = look.inkMuted)
        }
        if (!now.playing) {
            Box(
                Modifier.fillMaxSize().background(look.scrim),
                contentAlignment = Alignment.Center,
            ) {
                Spinner(32.dp)
            }
        }
    }
}

@Composable
private fun SeekControl(
    now: CastNow,
    duration: Long,
    act: (suspend LiveSession.() -> Unit) -> Unit,
) {
    val look = look
    val position = rememberCastPosition(now)
    var scrub by remember(now.title) { mutableStateOf<Float?>(null) }
    val shown = scrub?.let { (it * duration).toLong() } ?: position
    val fraction = (shown.toFloat() / duration.toFloat()).coerceIn(0f, 1f)
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        TrackSlider(
            fraction = fraction,
            onChange = { if (now.canSeek) scrub = it },
            onFinish = { value ->
                if (now.canSeek) {
                    scrub = null
                    val ms = (value * duration).toLong().coerceAtLeast(0)
                    act { castCommand(CastCommand.SeekTo(ms.toULong())) }
                }
            },
            enabled = now.canSeek,
            label = stringResource(R.string.player_seek),
        )
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 4.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(timestamp(shown), color = look.inkMuted, style = Type.xs)
            Text("-${timestamp(duration - shown)}", color = look.inkMuted, style = Type.xs)
        }
    }
}

@Composable
private fun Transport(now: CastNow, act: (suspend LiveSession.() -> Unit) -> Unit) {
    val back = when (now.seekIcon) {
        SeekIcon.FIVE -> Icons.Replay5
        SeekIcon.TEN -> Icons.Replay10
        SeekIcon.THIRTY -> Icons.Replay30
        SeekIcon.FAST -> Icons.FastRewind
    }
    val forward = when (now.seekIcon) {
        SeekIcon.FIVE -> Icons.Forward5
        SeekIcon.TEN -> Icons.Forward10
        SeekIcon.THIRTY -> Icons.Forward30
        SeekIcon.FAST -> Icons.FastForward
    }
    val seconds = now.seekStepMs.toDouble() / 1000.0
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceEvenly,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RoundButton(
            Icons.SkipPrevious,
            stringResource(R.string.player_previous),
            { act { castCommand(CastCommand.Previous) } },
            frosted = false,
            size = 44.dp,
            iconSize = 28.dp,
            enabled = now.playing,
        )
        RoundButton(
            back,
            now.seekBackLabel,
            { act { castCommand(CastCommand.SeekBy(-seconds)) } },
            frosted = false,
            size = 48.dp,
            iconSize = 30.dp,
            enabled = now.canSeek,
        )
        BrandRoundButton(
            if (now.paused) Icons.PlayArrow else Icons.Pause,
            stringResource(if (now.paused) R.string.cast_bar_play else R.string.cast_bar_pause),
            { act { castCommand(CastCommand.TogglePause) } },
            size = 72.dp,
            iconSize = 36.dp,
            enabled = now.playing,
        )
        RoundButton(
            forward,
            now.seekForwardLabel,
            { act { castCommand(CastCommand.SeekBy(seconds)) } },
            frosted = false,
            size = 48.dp,
            iconSize = 30.dp,
            enabled = now.canSeek,
        )
        RoundButton(
            Icons.SkipNext,
            stringResource(R.string.player_next),
            { act { castCommand(CastCommand.Next) } },
            frosted = false,
            size = 44.dp,
            iconSize = 28.dp,
            enabled = now.playing,
        )
    }
}

@Composable
private fun VolumeControl(now: CastNow, act: (suspend LiveSession.() -> Unit) -> Unit) {
    val look = look
    var volume by remember(now.volume) { mutableFloatStateOf(now.volume.toFloat()) }
    var sent by remember(now.volume) { mutableIntStateOf(now.volume.roundToInt()) }
    val muted = now.muted || volume <= 0f
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RoundButton(
            if (muted) Icons.VolumeOff else Icons.VolumeUp,
            stringResource(if (muted) R.string.player_unmute else R.string.player_mute),
            { act { castCommand(CastCommand.ToggleMute) } },
            frosted = false,
            size = 40.dp,
            iconSize = 24.dp,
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
            label = stringResource(R.string.player_volume),
        )
        Text(
            volume.roundToInt().toString(),
            Modifier.width(36.dp),
            color = look.inkMuted,
            style = Type.sm,
            textAlign = TextAlign.End,
            maxLines = 1,
        )
    }
}

@Composable
private fun TrackRows(now: CastNow, onPick: (Picker) -> Unit) {
    val look = look
    if (!now.showAudio && !now.showSubtitles && !now.showChapters && !now.showVersion) return
    Column(
        Modifier
            .fillMaxWidth()
            .clip(Shapes.card)
            .background(look.inset)
            .border(1.dp, look.surfaceBorder, Shapes.card)
            .padding(4.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        if (now.showAudio) {
            ListRow(
                stringResource(R.string.player_audio),
                { onPick(Picker.Audio) },
                icon = Icons.Audiotrack,
                value = now.audioLabel ?: stringResource(R.string.player_audio),
            )
        }
        if (now.showSubtitles) {
            ListRow(
                stringResource(R.string.player_subtitles),
                { onPick(Picker.Subtitles) },
                icon = Icons.ClosedCaption,
                value = now.subtitleLabel ?: stringResource(R.string.player_subtitles),
            )
        }
        if (now.showChapters) {
            ListRow(
                stringResource(R.string.player_chapters),
                { onPick(Picker.Chapters) },
                icon = Icons.ViewList,
                value = now.chapterLabel,
            )
        }
        if (now.showVersion) {
            ListRow(
                stringResource(R.string.player_version),
                { onPick(Picker.Versions) },
                icon = Icons.Tv,
                value = now.versionLabel,
            )
        }
    }
}

@Composable
private fun PickerDialog(
    which: Picker,
    now: CastNow,
    act: (suspend LiveSession.() -> Unit) -> Unit,
    onDismiss: () -> Unit,
) {
    val look = look
    val title = when (which) {
        Picker.Audio -> R.string.player_audio
        Picker.Subtitles -> R.string.player_subtitles
        Picker.Chapters -> R.string.player_chapters
        Picker.Versions -> R.string.player_version
    }
    val entries: List<PickerEntry> = when (which) {
        Picker.Audio -> now.audioChoices.map { choice ->
            PickerEntry(
                "audio:${choice.index}",
                choice.label,
                null,
                choice.chosen,
            ) {
                act { castCommand(CastCommand.SetAudio(choice.index)) }
                onDismiss()
            }
        }
        Picker.Subtitles -> now.subtitleChoices.map { choice ->
            PickerEntry(
                "subtitle:${choice.index}",
                choice.label,
                null,
                choice.chosen,
            ) {
                act { castCommand(CastCommand.SetSubtitle(choice.index)) }
                onDismiss()
            }
        }
        Picker.Chapters -> now.chapters.mapIndexed { index, chapter ->
            PickerEntry(
                "chapter:$index",
                chapter.name,
                timestamp(chapter.startMs.toLong()),
                chapter.current,
            ) {
                act { castCommand(CastCommand.SeekTo(chapter.startMs)) }
                onDismiss()
            }
        }
        Picker.Versions -> now.versions.map { version ->
            PickerEntry(
                "version:${version.id}",
                version.name,
                null,
                version.chosen,
            ) {
                act { castCommand(CastCommand.SetVersion(version.id)) }
                onDismiss()
            }
        }
    }
    Dialog(onDismissRequest = onDismiss) {
        Themed(look) {
            Column(
                Modifier
                    .widthIn(max = 480.dp)
                    .fillMaxWidth()
                    .padding(16.dp)
                    .clip(Shapes.panel)
                    .background(look.surface)
                    .padding(8.dp),
            ) {
                Text(
                    stringResource(title),
                    Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                    style = Type.lg,
                    fontWeight = FontWeight.SemiBold,
                )
                LazyColumn(Modifier.fillMaxWidth().heightIn(max = 420.dp)) {
                    items(entries, key = { it.key }) { entry ->
                        ListRow(entry.label, entry.onPick, value = entry.value, chosen = entry.chosen)
                    }
                }
            }
        }
    }
}
