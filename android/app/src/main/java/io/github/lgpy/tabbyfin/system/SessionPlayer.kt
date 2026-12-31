package io.github.lgpy.tabbyfin.system

import android.os.Looper
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import androidx.media3.common.SimpleBasePlayer
import androidx.media3.common.Tracks
import androidx.media3.common.util.UnstableApi
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import io.github.lgpy.tabbyfin.Playing
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.PlayerCommand
import io.github.lgpy.tabbyfin.bridge.SystemState
import kotlin.math.roundToLong

/**
 * The media session's view of the one player that really runs: a SimpleBasePlayer reflecting
 * [Playing] and sending [PlayerCommand]s back through [send], so the lock screen, the notification
 * and headset buttons control the Rust engine rather than a second player.
 */
@OptIn(UnstableApi::class)
internal class SessionPlayer(private val send: (PlayerCommand) -> Unit) : SimpleBasePlayer(Looper.getMainLooper()) {
    private var system: SystemState? = null
    private var art: ByteArray? = null
    private var artItem: String? = null
    private var metadataItem: String? = null
    private var metadataArt: ByteArray? = null
    private var metadata: MediaMetadata = MediaMetadata.EMPTY
    private var positionSource: Playing? = null
    private val position = SimpleBasePlayer.PositionSupplier { positionSource?.position() ?: 0L }
    private var current: SimpleBasePlayer.State = emptyState()

    /** Show [now] (or nothing) as it was told, with the item's cover once fetched. */
    fun update(now: Playing?, system: SystemState?, artwork: ByteArray?) {
        this.system = system
        if (now == null) {
            positionSource = null
            art = null
            artItem = null
            current = emptyState()
        } else {
            positionSource = now
            if (artItem != now.state.item.id || artwork !== art) {
                art = artwork
                artItem = now.state.item.id
            }
            current = stateOf(now)
        }
        invalidateState()
    }

    private fun stateOf(now: Playing): SimpleBasePlayer.State {
        val state = now.state
        val item = state.item
        val data = SimpleBasePlayer.MediaItemData.Builder(item.id)
            .setMediaItem(MediaItem.Builder().setMediaId(item.id).build())
            .setMediaMetadata(metadataOf(item))
            .setTracks(Tracks.EMPTY)
            .setDurationUs(state.durationMs?.toLong()?.times(1000) ?: C.TIME_UNSET)
            .setIsSeekable(true)
            .build()
        val commands = Player.Commands.Builder()
            .add(Player.COMMAND_PLAY_PAUSE)
            .add(Player.COMMAND_PREPARE)
            .add(Player.COMMAND_STOP)
            .add(Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM)
            .add(Player.COMMAND_SEEK_TO_DEFAULT_POSITION)
            .add(Player.COMMAND_SEEK_BACK)
            .add(Player.COMMAND_SEEK_FORWARD)
            .add(Player.COMMAND_GET_TIMELINE)
            .add(Player.COMMAND_GET_CURRENT_MEDIA_ITEM)
            .add(Player.COMMAND_GET_METADATA)
            .add(Player.COMMAND_GET_TRACKS)
            .add(Player.COMMAND_GET_AUDIO_ATTRIBUTES)
            .add(Player.COMMAND_RELEASE)
            .addIf(Player.COMMAND_SEEK_TO_NEXT, state.canNext)
            .addIf(Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM, state.canNext)
            .addIf(Player.COMMAND_SEEK_TO_PREVIOUS, state.canPrevious)
            .addIf(Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM, state.canPrevious)
            .build()
        val step = ((system?.seekStep ?: DEFAULT_SEEK_STEP) * 1000).roundToLong().coerceAtLeast(1000L)
        val speed = state.speed.toFloat().takeIf { it > 0f } ?: 1f
        return SimpleBasePlayer.State.Builder()
            .setAvailableCommands(commands)
            .setPlaylist(listOf(data))
            .setCurrentMediaItemIndex(0)
            .setPlayWhenReady(!state.paused, Player.PLAY_WHEN_READY_CHANGE_REASON_REMOTE)
            .setPlaybackState(if (state.loading) Player.STATE_BUFFERING else Player.STATE_READY)
            .setIsLoading(state.loading)
            .setRepeatMode(Player.REPEAT_MODE_OFF)
            .setShuffleModeEnabled(false)
            .setPlaybackParameters(PlaybackParameters(speed))
            .setSeekBackIncrementMs(step)
            .setSeekForwardIncrementMs(step)
            .setContentPositionMs(position)
            .build()
    }

    private fun metadataOf(item: Card): MediaMetadata {
        if (metadataItem == item.id && metadataArt === art) return metadata
        metadataItem = item.id
        metadataArt = art
        val line = item.line.trim()
        val builder = MediaMetadata.Builder()
            .setTitle(item.title)
            .setDisplayTitle(item.title)
            .setMediaType(MediaMetadata.MEDIA_TYPE_VIDEO)
        if (line.isNotEmpty()) {
            builder.setArtist(line)
            builder.setSubtitle(line)
        }
        val artwork = art
        if (artwork != null) builder.setArtworkData(artwork, MediaMetadata.PICTURE_TYPE_FRONT_COVER)
        metadata = builder.build()
        return metadata
    }

    private fun emptyState(): SimpleBasePlayer.State = SimpleBasePlayer.State.Builder()
        .setAvailableCommands(Player.Commands.Builder().add(Player.COMMAND_RELEASE).build())
        .setPlaybackState(Player.STATE_IDLE)
        .setPlayWhenReady(false, Player.PLAY_WHEN_READY_CHANGE_REASON_REMOTE)
        .build()

    override fun getState(): SimpleBasePlayer.State = current

    override fun handleSetPlayWhenReady(playWhenReady: Boolean): ListenableFuture<*> {
        send(PlayerCommand.SetPaused(paused = !playWhenReady))
        return Futures.immediateVoidFuture()
    }

    override fun handleSeek(mediaItemIndex: Int, positionMs: Long, seekCommand: Int): ListenableFuture<*> {
        val step = system?.seekStep ?: DEFAULT_SEEK_STEP
        when (seekCommand) {
            Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM ->
                send(PlayerCommand.SeekTo(positionMs.coerceAtLeast(0L).toULong()))
            Player.COMMAND_SEEK_TO_DEFAULT_POSITION -> send(PlayerCommand.SeekTo(0UL))
            Player.COMMAND_SEEK_BACK -> send(PlayerCommand.SeekBy(-step))
            Player.COMMAND_SEEK_FORWARD -> send(PlayerCommand.SeekBy(step))
            Player.COMMAND_SEEK_TO_NEXT,
            Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
            -> send(PlayerCommand.Next)
            Player.COMMAND_SEEK_TO_PREVIOUS,
            Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
            -> send(PlayerCommand.Previous)
        }
        return Futures.immediateVoidFuture()
    }

    override fun handlePrepare(): ListenableFuture<*> = Futures.immediateVoidFuture()

    override fun handleStop(): ListenableFuture<*> {
        send(PlayerCommand.Stop)
        return Futures.immediateVoidFuture()
    }

    override fun handleRelease(): ListenableFuture<*> = Futures.immediateVoidFuture()

    private companion object {
        const val DEFAULT_SEEK_STEP = 10.0
    }
}
