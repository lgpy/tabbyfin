package io.github.lgpy.tabbyfin

import android.os.SystemClock
import io.github.lgpy.tabbyfin.bridge.NoticeDoes
import io.github.lgpy.tabbyfin.bridge.NoticeAction
import io.github.lgpy.tabbyfin.bridge.LiveSession
import io.github.lgpy.tabbyfin.bridge.NoticeKind
import io.github.lgpy.tabbyfin.bridge.PlayerState
import io.github.lgpy.tabbyfin.bridge.SessionEvent
import io.github.lgpy.tabbyfin.bridge.SessionInfo
import io.github.lgpy.tabbyfin.bridge.SessionListener
import io.github.lgpy.tabbyfin.bridge.Subtitles
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update

/** What plays, and when its position was true. */
data class Playing(val state: PlayerState, val at: Long = System.nanoTime()) {
    /** Where it has got to by now, in milliseconds: the engine doesn't tell of each second. */
    fun position(): Long {
        val told = state.positionMs.toLong()
        if (state.paused || state.loading) return told
        val ran = ((System.nanoTime() - at) / 1e6 * state.speed).toLong()
        val end = state.durationMs?.toLong() ?: Long.MAX_VALUE
        return (told + ran).coerceIn(0, end)
    }
}

/**
 * A signed-in account: its [live] session, and what that says, as flows. [offline] its server
 * doesn't answer, and only what's downloaded can be watched.
 */
class Signed(val info: SessionInfo, val offline: Boolean = false) : SessionListener {
    lateinit var live: LiveSession
        internal set

    private val nowPlaying = MutableStateFlow<Playing?>(null)
    private val cues = MutableStateFlow(Subtitles(emptyList(), 0f))
    private val changes = MutableStateFlow(0)
    private val downloadChanges = MutableStateFlow(0)
    private val togetherChanges = MutableStateFlow(0)
    private val over = MutableStateFlow(false)
    private val said = MutableSharedFlow<SessionEvent.Notice>(extraBufferCapacity = 16)

    /** `null` while nothing plays. */
    val playing: StateFlow<Playing?> = nowPlaying
    val subtitles: StateFlow<Subtitles> = cues

    /** Counts up when something was watched or marked: a page asks for its items again. */
    val userData: StateFlow<Int> = changes

    /** Count up when the downloads, or the cast and the group, changed: see [watch]. */
    val downloads: StateFlow<Int> get() = downloadChanges
    val together: StateFlow<Int> get() = togetherChanges

    /** The server refused the token. */
    val expired: StateFlow<Boolean> = over

    /** What to say in passing. */
    val notices: SharedFlow<SessionEvent.Notice> = said

    private var kept = 0L

    /** Has what was watched noted, for *Pick for me*: as the app comes to the front, at most every quarter of an hour. */
    suspend fun keepWatched() {
        val now = SystemClock.elapsedRealtime()
        if (offline || kept != 0L && now - kept < 15 * 60_000) return
        live.keepWatched(opening = true)
        kept = now
    }

    /** Says that something went wrong. */
    fun say(problem: String) {
        said.tryEmit(SessionEvent.Notice(NoticeKind.ERROR, null, problem, null))
    }

    /** Says that [title] is on its way, with a way to the downloads. */
    fun downloading(title: String, words: String, downloads: String) {
        said.tryEmit(
            SessionEvent.Notice(NoticeKind.INFO, title, words, NoticeAction(downloads, NoticeDoes.OpenDownloads)),
        )
    }

    /** Says something in passing that went well. */
    fun tell(words: String) {
        said.tryEmit(SessionEvent.Notice(NoticeKind.SUCCESS, null, words, null))
    }

    override fun onPlayer(state: PlayerState?) {
        nowPlaying.value = state?.let(::Playing)
    }

    override fun onSubtitles(subtitles: Subtitles) {
        cues.value = subtitles
    }

    override fun onEvent(event: SessionEvent) {
        when (event) {
            is SessionEvent.Notice -> said.tryEmit(event)
            SessionEvent.UserData -> changes.update { it + 1 }
            SessionEvent.Downloads -> downloadChanges.update { it + 1 }
            SessionEvent.Together -> togetherChanges.update { it + 1 }
            SessionEvent.Expired -> over.value = true
            SessionEvent.PlaybackStarted, SessionEvent.PlaybackEnded -> Unit
        }
    }
}
