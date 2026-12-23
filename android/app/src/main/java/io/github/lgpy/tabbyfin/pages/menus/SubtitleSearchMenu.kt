package io.github.lgpy.tabbyfin.pages.menus

import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.PlayerState
import io.github.lgpy.tabbyfin.bridge.SubtitleLanguage
import io.github.lgpy.tabbyfin.bridge.SubtitleSearchResult
import io.github.lgpy.tabbyfin.ui.Hairline
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.PlayerSheet
import io.github.lgpy.tabbyfin.ui.SheetFailed
import io.github.lgpy.tabbyfin.ui.SheetLoading
import io.github.lgpy.tabbyfin.ui.SheetMessage
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.launch

private sealed interface SearchState {
    data object Loading : SearchState
    data class Loaded(val results: List<SubtitleSearchResult>) : SearchState
    data class Failed(val problem: String) : SearchState
}

/** The server's subtitle providers asked for a language, with the one picked downloaded. */
@Composable
fun SubtitleSearchMenu(state: PlayerState, onClose: () -> Unit) {
    val signed = LocalSigned.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val itemId = state.item.id
    var language by remember(itemId) { mutableStateOf<String?>(null) }
    var languages by remember(itemId) { mutableStateOf<List<SubtitleLanguage>>(emptyList()) }
    var setupProblem by remember(itemId) { mutableStateOf<String?>(null) }
    var setupAttempt by remember(itemId) { mutableIntStateOf(0) }
    var picking by remember(itemId) { mutableStateOf(false) }
    var search by remember(itemId) { mutableStateOf<SearchState>(SearchState.Loading) }
    var searchAttempt by remember(itemId) { mutableIntStateOf(0) }
    var busy by remember(itemId) { mutableStateOf(false) }
    var notice by remember(itemId) { mutableStateOf<String?>(null) }

    LaunchedEffect(signed, itemId, setupAttempt) {
        setupProblem = null
        try {
            val initial = signed.live.subtitleSearchLanguage()
            val server = signed.live.subtitleSearchLanguages()
            language = initial
            languages = server
        } catch (error: BridgeException) {
            setupProblem = error.words(context)
        }
    }
    LaunchedEffect(signed, itemId, language, searchAttempt) {
        val code = language ?: return@LaunchedEffect
        search = SearchState.Loading
        search = try {
            SearchState.Loaded(signed.live.searchSubtitles(itemId, code))
        } catch (error: BridgeException) {
            SearchState.Failed(error.words(context))
        }
    }

    val code = language
    val choices = if (code != null && languages.none { it.code == code }) {
        listOf(SubtitleLanguage(code, code)) + languages
    } else {
        languages
    }
    val languageName = code?.let { wanted -> choices.firstOrNull { it.code == wanted }?.name ?: wanted }.orEmpty()
    val currentSearch = search
    val currentProblem = setupProblem
    val currentNotice = notice

    if (picking) {
        PlayerSheet(stringResource(R.string.subtitle_search_language), { picking = false }) {
            if (choices.isEmpty()) {
                item(key = "languages-loading") { SheetLoading() }
            } else {
                items(choices, key = { "language-${it.code}" }) { choice ->
                    ListRow(
                        choice.name,
                        {
                            language = choice.code
                            notice = null
                            picking = false
                        },
                        chosen = choice.code == code,
                    )
                }
            }
        }
    } else {
        PlayerSheet(stringResource(R.string.subtitle_search_title), onClose) {
            if (currentProblem != null && code == null) {
                item(key = "search-setup-problem") {
                    SheetFailed(currentProblem, { setupAttempt++ })
                }
            } else if (code == null) {
                item(key = "search-setup-loading") { SheetLoading() }
            } else {
                item(key = "search-item") { MenuNote(state.item.title) }
                item(key = "search-language") {
                    ListRow(
                        stringResource(R.string.subtitle_search_language),
                        {
                            notice = null
                            picking = true
                        },
                        icon = Icons.Translate,
                        value = languageName,
                        leads = true,
                    )
                }
                item(key = "search-divider") { Hairline(Modifier.padding(vertical = 8.dp)) }
                when (currentSearch) {
                    SearchState.Loading -> item(key = "search-loading") {
                        SheetMessage(stringResource(R.string.subtitle_search_searching))
                    }
                    is SearchState.Failed -> item(key = "search-failed") {
                        SheetFailed(currentSearch.problem, { searchAttempt++ })
                    }
                    is SearchState.Loaded -> {
                        if (currentSearch.results.isEmpty()) {
                            item(key = "search-empty") {
                                SheetMessage(stringResource(R.string.subtitle_search_none, languageName))
                            }
                        } else {
                            itemsIndexed(
                                currentSearch.results,
                                key = { index, result -> "result-$index-${result.id}" },
                            ) { _, result ->
                                val playable = !busy
                                ListRow(
                                    result.name,
                                    if (playable) {
                                        {
                                            busy = true
                                            notice = null
                                            scope.launch {
                                                try {
                                                    if (signed.live.downloadSubtitle(itemId, result.id)) {
                                                        onClose()
                                                    } else {
                                                        notice = context.getString(R.string.subtitle_search_not_downloaded)
                                                    }
                                                } catch (error: BridgeException) {
                                                    notice = error.words(context)
                                                } finally {
                                                    busy = false
                                                }
                                            }
                                        }
                                    } else {
                                        null
                                    },
                                    icon = if (result.exact) Icons.CheckCircle else Icons.Subtitles,
                                    line = result.detail.takeIf { it.isNotEmpty() },
                                    enabled = playable,
                                )
                            }
                            if (busy) {
                                item(key = "search-downloading") {
                                    SheetMessage(stringResource(R.string.subtitle_search_downloading))
                                }
                            }
                        }
                    }
                }
                if (currentNotice != null) {
                    item(key = "search-notice") { MenuNote(currentNotice) }
                }
            }
        }
    }
}
