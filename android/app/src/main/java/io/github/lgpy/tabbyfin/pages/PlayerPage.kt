package io.github.lgpy.tabbyfin.pages

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.VideoSurface
import io.github.lgpy.tabbyfin.bridge.PlayerCommand
import io.github.lgpy.tabbyfin.ui.Face
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Look
import io.github.lgpy.tabbyfin.ui.Mascot
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Themed
import io.github.lgpy.tabbyfin.ui.Type
import kotlinx.coroutines.delay

/** What plays, edge to edge, with its controls over it. */
@Composable
fun PlayerPage() {
    val signed = LocalSigned.current
    val playing by signed.playing.collectAsStateWithLifecycle()
    val now = playing ?: return
    val state = now.state
    var shown by remember { mutableStateOf(true) }
    var position by remember { mutableLongStateOf(0) }
    LaunchedEffect(now) {
        while (true) {
            position = now.position()
            delay(250)
        }
    }
    fun tell(command: PlayerCommand) = signed.live.player(command)
    BackHandler { tell(PlayerCommand.Stop) }
    Themed(Look.OverVideo) {
        Box(
            Modifier.fillMaxSize().background(Color.Black).clickable(remember { MutableInteractionSource() }, null) { shown = !shown },
        ) {
            VideoSurface.Video(Modifier.fillMaxSize())
            if (state.loading) Mascot(Face.Loading, Modifier.align(Alignment.Center))
            if (shown) Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing).padding(12.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    RoundButton(Icons.ArrowBack, stringResource(R.string.shell_back), { tell(PlayerCommand.Stop) })
                    Column {
                        Text(state.item.title, style = Type.lg)
                        Text(state.item.line, style = Type.sm)
                    }
                }
                Box(Modifier.weight(1f))
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    RoundButton(
                        if (state.paused) Icons.PlayArrow else Icons.Pause,
                        stringResource(if (state.paused) R.string.player_pip_play else R.string.player_pip_pause),
                        { tell(PlayerCommand.TogglePause) },
                    )
                    Text("${position / 1000} / ${(state.durationMs ?: 0uL) / 1000uL}", style = Type.sm)
                }
            }
        }
    }
}
