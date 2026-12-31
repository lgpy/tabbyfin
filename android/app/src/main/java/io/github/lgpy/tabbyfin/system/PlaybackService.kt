package io.github.lgpy.tabbyfin.system

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.util.Log
import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.DefaultMediaNotificationProvider
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import io.github.lgpy.tabbyfin.MainActivity
import io.github.lgpy.tabbyfin.Playing
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Signed
import io.github.lgpy.tabbyfin.Standing
import io.github.lgpy.tabbyfin.TabbyfinApp
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.PlayerCommand
import io.github.lgpy.tabbyfin.bridge.SystemState
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/**
 * The playback foreground service: a Media3 media session that shows what the Rust engine plays
 * on the lock screen and in the notification, and takes their buttons, headset buttons and the
 * system's requests back to the session. It starts while something plays and stops with playback
 * or the signed-in session; it never outlives either.
 */
@OptIn(UnstableApi::class)
class PlaybackService : MediaSessionService() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var watch: Job? = null
    private var artJob: Job? = null
    private var artItem: String? = null
    private var artUrl: String? = null
    private var artBytes: ByteArray? = null
    private var system: SystemState? = null
    private var session: MediaSession? = null
    private var player: SessionPlayer? = null
    private lateinit var audio: AudioFocus

    override fun onCreate() {
        super.onCreate()
        val app = application as TabbyfinApp
        setMediaNotificationProvider(
            DefaultMediaNotificationProvider.Builder(this)
                .setChannelId(CHANNEL)
                .setChannelName(R.string.settings_section_playback)
                .build()
                .also { it.setSmallIcon(android.R.drawable.ic_media_play) },
        )
        setListener(object : MediaSessionService.Listener {
            override fun onForegroundServiceStartNotAllowedException() {
                // Android 12+ wouldn't let the service come to the front from the background:
                // playback goes on, and the app starts the service again when it is in front.
                Log.w(TAG, "the playback service couldn't enter the foreground")
            }
        })
        audio = AudioFocus(
            this,
            pause = { send(PlayerCommand.SetPaused(paused = true)) },
            resume = {
                // A video waits for the app to be seen again (PictureInPicture.onHidden).
                if (app.onScreen || system?.pipAspect == null) send(PlayerCommand.SetPaused(paused = false))
            },
        )
        val view = SessionPlayer(::send)
        player = view
        val media = MediaSession.Builder(this, view)
            .setSessionActivity(openApp())
            .setPeriodicPositionUpdateEnabled(true)
            .build()
        session = media
        addSession(media)
        scope.launch {
            app.accounts.standing.collect { standing ->
                watch?.cancel()
                val signed = (standing as? Standing.SignedIn)?.signed
                if (signed == null) {
                    show(null, null)
                    stopSelf()
                    return@collect
                }
                watch = launch {
                    signed.playing.collect { playing -> refresh(signed, playing) }
                }
            }
        }
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? = session

    override fun onTaskRemoved(rootIntent: Intent?) {
        // The task is gone: stop what plays rather than leaving it unseen, as the old app's
        // process ending did.
        currentSigned()?.let { it.live.player(PlayerCommand.Stop) }
        stopSelf()
    }

    override fun onDestroy() {
        watch?.cancel()
        artJob?.cancel()
        scope.cancel()
        audio.release()
        session?.let { media ->
            removeSession(media)
            media.release()
        }
        session = null
        player?.release()
        player = null
        super.onDestroy()
    }

    private suspend fun refresh(signed: Signed, playing: Playing?) {
        if (playing == null) {
            system = null
            artJob?.cancel()
            artItem = null
            artUrl = null
            artBytes = null
            audio.update(null, null)
            show(null, null)
            stopSelf()
            return
        }
        system = try {
            signed.live.systemState()
        } catch (_: BridgeException) {
            system
        }
        val state = playing.state
        val url = state.item.landscape ?: state.item.poster ?: state.item.backdrop
        if (artItem != state.item.id || artUrl != url) {
            artJob?.cancel()
            artItem = state.item.id
            artUrl = url
            artBytes = null
            if (url != null) {
                val item = state.item.id
                artJob = scope.launch {
                    val bytes = Artwork.fetch(url)
                    if (bytes != null && artItem == item && artUrl == url) {
                        artBytes = bytes
                        val now = signed.playing.value
                        if (now != null && now.state.item.id == item) {
                            show(now, bytes)
                        }
                    }
                }
            }
        }
        audio.update(playing, system)
        show(playing, artBytes)
    }

    private fun show(playing: Playing?, artwork: ByteArray?) {
        player?.update(playing, system, artwork)
    }

    private fun send(command: PlayerCommand) {
        currentSigned()?.let { it.live.player(command) }
    }

    private fun currentSigned(): Signed? {
        val app = application as? TabbyfinApp ?: return null
        return (app.accounts.standing.value as? Standing.SignedIn)?.signed
    }

    private fun openApp(): PendingIntent {
        val intent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        return PendingIntent.getActivity(
            this,
            0,
            intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
    }

    companion object {
        private const val TAG = "TabbyfinPlayback"
        private const val CHANNEL = "tabbyfin_playback"

        /** Starts the service while the app is in front; the service itself goes foreground while playing. */
        fun start(context: Context) {
            try {
                context.startService(Intent(context, PlaybackService::class.java))
            } catch (problem: IllegalStateException) {
                Log.w(TAG, "playback couldn't start in the background", problem)
            }
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, PlaybackService::class.java))
        }
    }
}
