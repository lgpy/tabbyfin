package io.github.lgpy.tabbyfin.pages.library

import android.content.Context
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.LiveSession
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch

/**
 * A library grid's loaded pages: asks for pages as their rows come into view, keeps them, and
 * drops the answers of a view that was changed while they were on their way.
 */
@Stable
class LibraryPager(
    private val id: String,
    val pageSize: Int,
    private val live: LiveSession,
    private val context: Context,
    private val scope: CoroutineScope,
) {
    var total by mutableStateOf<Int?>(null)
        private set
    var letters by mutableStateOf(false)
        private set
    var problem by mutableStateOf<String?>(null)
        private set
    var version by mutableIntStateOf(0)
        private set

    private val pages = mutableStateMapOf<Int, List<Card?>>()
    private val failed = mutableStateMapOf<Int, Boolean>()
    private val inFlight = mutableSetOf<Int>()
    private val jobs = mutableListOf<Job>()
    private var generation = 0

    /** What went wrong with a page since they were last all asked for. */
    private var wrong: String? = null
    private var visible: Set<Int> = emptySet()

    fun card(index: Int): Card? {
        val page = index / pageSize
        return pages[page]?.getOrNull(index % pageSize)
    }

    /** Forgets what was loaded and asks for the first page again. */
    fun restart() {
        generation++
        jobs.forEach { it.cancel() }
        jobs.clear()
        inFlight.clear()
        pages.clear()
        failed.clear()
        visible = emptySet()
        total = null
        letters = false
        problem = null
        wrong = null
        version++
        request(0)
    }

    /** The pages on screen now: their rows reaching a page asks for it once. */
    fun show(now: Set<Int>) {
        for (page in visible - now) {
            failed.remove(page)
        }
        visible = now
        for (page in now) {
            val count = total
            if (count != null && page * pageSize >= count) continue
            if (!pages.containsKey(page) && !inFlight.contains(page) && failed[page] != true) {
                request(page)
            }
        }
    }

    private fun request(page: Int, replacing: Boolean = false) {
        if (page < 0 || inFlight.contains(page) || failed[page] == true) return
        if (!replacing && pages.containsKey(page)) return
        inFlight.add(page)
        val asking = generation
        jobs += scope.launch {
            try {
                val grid = live.libraryPage(id, page.toUInt())
                if (asking != generation) return@launch
                total = grid.total.toInt()
                letters = grid.letters
                pages[page] = grid.cards.map { it.card }
                failed.remove(page)
                problem = null
            } catch (cancel: CancellationException) {
                throw cancel
            } catch (failure: BridgeException) {
                if (asking == generation) {
                    failed[page] = true
                    wrong = failure.words(context)
                    if (total == null) problem = wrong
                }
            } finally {
                if (asking == generation) inFlight.remove(page)
            }
        }
    }

    /** Re-fetches the pages loaded or on their way, keeping the cards on screen until they come. */
    fun refresh() {
        if (total == null) {
            restart()
            return
        }
        val wanted = (pages.keys + inFlight + visible).sorted()
        generation++
        jobs.forEach { it.cancel() }
        jobs.clear()
        inFlight.clear()
        failed.clear()
        problem = null
        wrong = null
        for (page in wanted) request(page, replacing = true)
        if (wanted.isEmpty()) request(0, replacing = true)
    }

    /** [refresh], waiting for the answers: gives back what went wrong. */
    suspend fun refreshed(): String? {
        refresh()
        val asking = generation
        jobs.toList().joinAll()
        return wrong.takeIf { asking == generation }
    }

    /** A failed first page, asked for again. */
    fun retry() = restart()
}
