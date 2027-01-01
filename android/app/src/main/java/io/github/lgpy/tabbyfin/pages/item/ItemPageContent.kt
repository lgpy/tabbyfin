package io.github.lgpy.tabbyfin.pages.item

import io.github.lgpy.tabbyfin.PageColours
import io.github.lgpy.tabbyfin.ui.wide
import io.github.lgpy.tabbyfin.ui.tv
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Route
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.CardKind
import io.github.lgpy.tabbyfin.bridge.ItemPage as ItemPageData
import io.github.lgpy.tabbyfin.bridge.PlayRequest
import io.github.lgpy.tabbyfin.bridge.PrimaryKind
import io.github.lgpy.tabbyfin.pageEnd
import io.github.lgpy.tabbyfin.pages.DownloadSheet
import io.github.lgpy.tabbyfin.pages.ItemMenu
import io.github.lgpy.tabbyfin.pages.DeletePlaylistSheet
import io.github.lgpy.tabbyfin.pages.PlaylistSheet
import io.github.lgpy.tabbyfin.pages.RenamePlaylistSheet
import io.github.lgpy.tabbyfin.pages.menus.SubtitleSearchMenu
import io.github.lgpy.tabbyfin.pages.menus.SubtitleSyncMenu
import io.github.lgpy.tabbyfin.pages.rememberDo
import io.github.lgpy.tabbyfin.pages.rememberPlay
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.CardShelf
import io.github.lgpy.tabbyfin.ui.Heading
import io.github.lgpy.tabbyfin.ui.ItemCard
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.Spinner
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.cardWidth
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.words

/** A version's track choice is unset until the viewer picks one. */
internal const val DEFAULT_TRACK = Int.MIN_VALUE

/**
 * An item's page on a phone: the picture band and its words, the synopsis, then the item's own
 * sections (seasons and episodes for a show, the rest of its season for an episode, posters or
 * playlist rows for a list, chapters for a film), its genres, cast, more like this and extras.
 * [answers] counts up when the page was asked for again, and its open season is too.
 */
@Composable
fun ItemPageContent(page: ItemPageData, answers: Int, onChanged: () -> Unit) {
    val look = look
    val navigator = LocalNavigator.current
    val signed = LocalSigned.current
    val context = LocalContext.current
    val links = LocalUriHandler.current
    val run = rememberDo()
    val playCard = rememberPlay()
    val card = page.card
    val kind = card.kind
    val id = card.id
    val isShow = kind == CardKind.SERIES || kind == CardKind.SEASON
    val isCollection = kind == CardKind.COLLECTION
    val isPlaylist = kind == CardKind.PLAYLIST
    val isEpisode = kind == CardKind.EPISODE
    val isFilm = kind == CardKind.MOVIE
    val phone = !wide && !tv
    // Once all of it has been watched nothing is up next: Play then starts it over.
    val next = page.upNext?.takeIf { phone && isShow && !it.watched }
    // Whether any of the show has been watched: until then the page says what it is.
    val started = next != null && (next.resumeMs != null || next.index != 1 || card.progress != null)
    if (phone) PageColours((page.series ?: card).poster)

    var version by rememberSaveable(id) { mutableIntStateOf(0) }
    val selectedIndex = version.coerceIn(0, (page.sources.size - 1).coerceAtLeast(0))
    val source = page.sources.getOrNull(selectedIndex)
    var audio by rememberSaveable(id) { mutableIntStateOf(DEFAULT_TRACK) }
    var subtitle by rememberSaveable(id) { mutableIntStateOf(DEFAULT_TRACK) }
    val audioChoice = audio.takeUnless { it == DEFAULT_TRACK }
    val subtitleChoice = subtitle.takeUnless { it == DEFAULT_TRACK }
    val chooseVersion: (Int) -> Unit = {
        version = it
        audio = DEFAULT_TRACK
        subtitle = DEFAULT_TRACK
    }

    var allEpisodes by rememberSaveable(id) { mutableStateOf(false) }
    var allSeasons by rememberSaveable(id) { mutableStateOf(false) }
    var overviewOpen by rememberSaveable(id) { mutableStateOf(false) }
    var more by remember { mutableStateOf(false) }
    var picking by remember { mutableStateOf<TrackPicker?>(null) }
    var download by remember { mutableStateOf(false) }
    var playlist by remember { mutableStateOf(false) }
    var mediaInfo by remember { mutableStateOf(false) }
    var searching by remember { mutableStateOf(false) }
    var syncing by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    var menuCard by remember { mutableStateOf<Card?>(null) }

    var chosenSeason by rememberSaveable(id) { mutableStateOf("") }
    val pageSeasonId = page.seasonId
    val openSeasonId = chosenSeason.ifEmpty { pageSeasonId ?: card.seasonId?.takeIf { isEpisode } ?: "" }
    var seasonState by remember(id, openSeasonId) { mutableStateOf<SeasonLoad>(SeasonLoad.Idle) }
    var seasonAttempt by remember(id, openSeasonId) { mutableIntStateOf(0) }
    LaunchedEffect(openSeasonId, seasonAttempt, pageSeasonId, answers) {
        if (openSeasonId.isNotEmpty() && openSeasonId != pageSeasonId) {
            // The episodes stay while they're asked for again.
            val before = seasonState as? SeasonLoad.Ready
            if (before == null) seasonState = SeasonLoad.Loading
            seasonState = try {
                SeasonLoad.Ready(signed.live.seasonPage(openSeasonId))
            } catch (problem: BridgeException) {
                before ?: SeasonLoad.Failed(problem.words(context))
            }
        } else {
            seasonState = SeasonLoad.Idle
        }
    }

    var children by remember(id) { mutableStateOf(page.children) }
    var entries by remember(id) { mutableStateOf(page.entries) }
    var childTotal by remember(id) { mutableIntStateOf(page.childrenTotal.toInt()) }
    var childPage by remember(id) { mutableIntStateOf(1) }
    var childLoading by remember(id) { mutableStateOf(false) }
    var childProblem by remember(id) { mutableStateOf<String?>(null) }
    var childAttempt by remember(id) { mutableIntStateOf(0) }
    LaunchedEffect(page) {
        children = page.children
        entries = page.entries
        childTotal = page.childrenTotal.toInt()
        childPage = 1
        childProblem = null
    }

    val startSelected: (String, ULong?) -> Unit = { targetId, startMs ->
        run {
            play(
                PlayRequest(
                    targetId,
                    startMs,
                    if (page.sources.size > 1) source?.id else null,
                    audioChoice,
                    subtitleChoice,
                ),
            )
        }
    }

    BoxWithConstraints(Modifier.fillMaxSize()) {
        val contentWidth = (maxWidth - Side * 2).coerceAtLeast(0.dp)
        val posterWidth = cardWidth(false)
        val posterGap = 10.dp
        val columns = ((contentWidth + posterGap) / (posterWidth + posterGap)).toInt().coerceAtLeast(1)
        val usingPageSeason = pageSeasonId != null && openSeasonId == pageSeasonId
        val loadedSeason = (seasonState as? SeasonLoad.Ready)?.page
        val episodes = if (usingPageSeason) page.episodes else loadedSeason?.episodes.orEmpty()
        val seasonFacts = if (usingPageSeason) page.seasonFacts else loadedSeason?.facts
        val seasonNext = if (usingPageSeason) page.upNext else loadedSeason?.next
        val seasonName = page.seasons.firstOrNull { it.id == openSeasonId }?.title
            ?: if (kind == CardKind.SEASON) card.title else ""
        val seasonLoading = openSeasonId.isNotEmpty() && !usingPageSeason &&
            (seasonState is SeasonLoad.Idle || seasonState is SeasonLoad.Loading)
        val seasonProblem = (seasonState as? SeasonLoad.Failed)?.message
        val loadedCount = if (isPlaylist) entries.size else children.size

        LazyColumn(
            Modifier.fillMaxSize(),
            contentPadding = PaddingValues(bottom = pageEnd()),
            verticalArrangement = Arrangement.spacedBy(24.dp),
        ) {
            item("hero") {
                val onPrimary = {
                    val primary = page.primary
                    if (primary != null) {
                        when (primary.kind) {
                            PrimaryKind.PLAY_ALL -> run { playChildren(card.id, false) }
                            PrimaryKind.RESUME -> startSelected(primary.targetId, primary.startMs)
                            PrimaryKind.PLAY -> startSelected(primary.targetId, null)
                        }
                    }
                }
                val onMore = { more = true }
                when {
                    next != null -> ShowHero(page, next, started, source, onPrimary, onMore)
                    phone && isFilm -> FilmHero(page, source, onPrimary, onMore)
                    else -> ItemHero(page, source, isShow, onPrimary, onMore)
                }
            }
            val says = !page.tagline.isNullOrEmpty() || !card.overview.isNullOrEmpty()
            if (says && !started) {
                item("summary") {
                    Summary(page, isShow, overviewOpen) { overviewOpen = !overviewOpen }
                }
            }
            // Beside a film, what goes with it; a show has its episodes first.
            val similar: () -> Unit = {
                if (page.similar.isNotEmpty()) {
                    item("similar") {
                        CardShelf(
                            stringResource(R.string.item_more_like_this),
                            page.similar,
                            onOpen = { navigator.open(it) },
                            onMenu = { menuCard = it },
                        )
                    }
                }
            }
            if (phone && isFilm) similar()
            if (isShow && phone) {
                if (page.seasons.isNotEmpty()) {
                    item("seasons") {
                        val folds = page.seasons.size > SEASONS
                        val seasons = if (folds && !allSeasons) page.seasons.filter { it.id == openSeasonId } else page.seasons
                        Column {
                            for (season in seasons) {
                                val open = season.id == openSeasonId
                                SeasonStrip(season, episodes.takeIf { open && it.isNotEmpty() }, next?.id, open) {
                                    chosenSeason = season.id
                                    allEpisodes = false
                                }
                            }
                            if (folds) {
                                MoreLine(
                                    if (allSeasons) stringResource(R.string.item_fewer)
                                    else stringResource(R.string.item_all_seasons, page.seasons.size.toString()),
                                ) { allSeasons = !allSeasons }
                            }
                        }
                    }
                }
                if (seasonLoading || seasonProblem != null) {
                    item("season-wait") { SeasonFacts("", null, seasonLoading, seasonProblem) { seasonAttempt++ } }
                }
                item("episodes") {
                    val ahead = ahead(episodes, next?.id)
                    Column {
                        for (episode in if (allEpisodes) episodes else ahead) {
                            EpisodeRow(
                                episode,
                                episode.card.id == next?.id,
                                { navigator.open(Route.Item(episode.card.id)) },
                            ) { menuCard = episode.card }
                        }
                        if (ahead.size < episodes.size) {
                            MoreLine(
                                if (allEpisodes) stringResource(R.string.item_fewer)
                                else stringResource(R.string.item_all_episodes, episodes.size.toString()),
                            ) { allEpisodes = !allEpisodes }
                        }
                    }
                }
                if (says && started) {
                    item("about") {
                        Column {
                            Heading(stringResource(R.string.item_about))
                            Summary(page, isShow, overviewOpen) { overviewOpen = !overviewOpen }
                        }
                    }
                }
            } else if (isShow) {
                if (page.seasons.isNotEmpty()) {
                    item("seasons") {
                        SeasonsShelf(page.seasons, openSeasonId) { chosenSeason = it }
                    }
                }
                if (openSeasonId.isNotEmpty()) {
                    item("season-heading") {
                        // The open season's name is under its poster already.
                        SeasonFacts(
                            seasonName.takeIf { page.seasons.isEmpty() }.orEmpty(),
                            seasonFacts,
                            seasonLoading,
                            seasonProblem,
                        ) { seasonAttempt++ }
                    }
                    item("episodes") {
                        EpisodeShelf(
                            seasonKey = openSeasonId,
                            episodes = episodes,
                            nextId = seasonNext?.id,
                            onOpen = { navigator.open(Route.Item(it)) },
                            onMenu = { menuCard = it },
                            onPlay = { episode ->
                                run { play(PlayRequest(episode.card.id, episode.card.resumeMs, null, null, null)) }
                            },
                        )
                    }
                }
            } else {
                if (isEpisode && episodes.size > 1) {
                    item("season-episodes") {
                        Column {
                            Heading(stringResource(R.string.item_episodes))
                            EpisodeShelf(
                                seasonKey = openSeasonId,
                                episodes = episodes,
                                nextId = null,
                                hereId = id,
                                onOpen = { navigator.open(Route.Item(it)) },
                                onMenu = { menuCard = it },
                                onPlay = {},
                            )
                        }
                    }
                }
                if (page.chapters.isNotEmpty()) {
                    item("chapters") {
                        ChaptersShelf(page.chapters) { startMs -> startSelected(card.id, startMs) }
                    }
                }
                if (isCollection || isPlaylist) {
                    item("children-title") {
                        Heading(stringResource(if (isCollection) R.string.item_in_this_collection else R.string.item_playlist))
                    }
                }
                if (isCollection) {
                    val rows = children.chunked(columns)
                    itemsIndexed(rows, key = { _, row -> row.firstOrNull()?.id ?: "row" }) { _, row ->
                        Row(
                            Modifier.fillMaxWidth().padding(horizontal = Side),
                            horizontalArrangement = Arrangement.spacedBy(posterGap),
                        ) {
                            for (child in row) {
                                ItemCard(
                                    child,
                                    onClick = { navigator.open(child) },
                                    modifier = Modifier.weight(1f),
                                    onMenu = { menuCard = child },
                                )
                            }
                            repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
                        }
                    }
                }
                if (isPlaylist) {
                    itemsIndexed(
                        entries,
                        key = { index, entry -> entry.entryId ?: "entry-$index" },
                    ) { index, entry ->
                        val entryId = entry.entryId
                        PlaylistRow(
                            entry = entry,
                            index = index,
                            onOpen = { navigator.open(entry.card) },
                            onMenu = { menuCard = entry.card },
                            onWatched = { run { setWatched(entry.card.id, !entry.card.watched) } },
                            onUp = if (index > 0 && entryId != null) {
                                {
                                    val moved = entries.toMutableList()
                                    val item = moved.removeAt(index)
                                    moved.add(index - 1, item)
                                    entries = moved
                                    run { movePlaylistEntry(card.id, entryId, (index - 1).toUInt()) }
                                }
                            } else null,
                            onDown = if (index + 1 < entries.size && entryId != null) {
                                {
                                    val moved = entries.toMutableList()
                                    val item = moved.removeAt(index)
                                    moved.add(index + 1, item)
                                    entries = moved
                                    run { movePlaylistEntry(card.id, entryId, (index + 1).toUInt()) }
                                }
                            } else null,
                            onRemove = if (entryId != null) {
                                {
                                    entries = entries.toMutableList().also { it.removeAt(index) }
                                    childTotal = (childTotal - 1).coerceAtLeast(0)
                                    run { removePlaylistEntry(card.id, entryId) }
                                }
                            } else null,
                        )
                    }
                }
            }
            if (isCollection || isPlaylist) {
                if (loadedCount < childTotal) {
                    item(key = "children-more") {
                        Box(
                            Modifier.fillMaxWidth().height(72.dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            if (childProblem != null) {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                                ) {
                                    Text(childProblem.orEmpty(), color = look.inkMuted, style = Type.sm)
                                    Button(
                                        stringResource(R.string.widget_retry),
                                        { childProblem = null; childAttempt++ },
                                        kind = Kind.Quiet,
                                    )
                                }
                            } else {
                                Spinner()
                            }
                        }
                        LaunchedEffect(childPage, childAttempt) {
                            if (childLoading) return@LaunchedEffect
                            childLoading = true
                            childProblem = null
                            try {
                                if (isPlaylist) {
                                    val more = signed.live.playlistPage(id, childPage.toUInt())
                                    if (more.isEmpty()) {
                                        childTotal = entries.size
                                    } else {
                                        entries = entries + more
                                        childPage += 1
                                    }
                                } else {
                                    val more = signed.live.itemChildren(id, childPage.toUInt())
                                    if (more.isEmpty()) {
                                        childTotal = children.size
                                    } else {
                                        children = children + more
                                        childPage += 1
                                    }
                                }
                            } catch (problem: BridgeException) {
                                childProblem = problem.words(context)
                            } finally {
                                childLoading = false
                            }
                        }
                    }
                }
            }
            if (page.genres.isNotEmpty() || page.studios.isNotEmpty() || page.tags.isNotEmpty()) {
                item("tags") { ItemTags(page) }
            }
            if (page.cast.isNotEmpty()) {
                item("cast") { CastShelf(page.cast) }
            }
            if (!phone || !isFilm) similar()
            if (page.extras.isNotEmpty()) {
                item("extras") {
                    CardShelf(
                        stringResource(R.string.item_extras),
                        page.extras,
                        onOpen = { playCard(it) },
                        landscape = true,
                    )
                }
            }
        }
    }

    if (more) {
        MoreSheet(
            page = page,
            source = source,
            selectedIndex = selectedIndex,
            audio = audioChoice,
            subtitle = subtitleChoice,
            onPick = { picking = it },
            onClose = { more = false },
            onFromStart = { startSelected(page.primary?.targetId ?: card.id, null) },
            onShuffle = { run { playChildren(card.id, true) } },
            onTrailer = {
                page.localTrailer?.let { playCard(it) } ?: page.trailerUrl?.let { links.openUri(it) }
            },
            onTogglePlayed = { run { setWatched(card.id, !card.watched) } },
            onToggleFavorite = { run { setFavorite(card.id, !card.favorite) } },
            onAddToPlaylist = { playlist = true },
            onDownload = { download = true },
            onMediaInfo = { mediaInfo = true },
            onVersion = chooseVersion,
            onSearchSubtitles = { searching = true },
            onSyncSubtitles = { syncing = true },
            onEditPlaylist = { renaming = true },
            onDeletePlaylist = { deleting = true },
        )
    }
    val picker = picking
    if (picker != null && source != null) {
        TrackSheet(
            picker,
            source,
            if (picker == TrackPicker.AUDIO) audioChoice else subtitleChoice,
            onPick = {
                if (picker == TrackPicker.AUDIO) audio = it ?: DEFAULT_TRACK else subtitle = it ?: DEFAULT_TRACK
                picking = null
                // Back where what's picked is shown.
                more = true
            },
            onClose = { picking = null },
        )
    }
    if (searching) SubtitleSearchMenu(card) { searching = false; onChanged() }
    if (syncing) SubtitleSyncMenu(card, null) { syncing = false; onChanged() }
    if (renaming) RenamePlaylistSheet(card) { renaming = false }
    if (deleting) DeletePlaylistSheet(card) { deleting = false }
    if (download) DownloadSheet(card) { download = false }
    if (playlist) PlaylistSheet(card) { playlist = false }
    if (mediaInfo && source != null) MediaInfoSheet(source) { mediaInfo = false }
    menuCard?.let { ItemMenu(it) { menuCard = null } }
}

/** The most seasons a phone's show page lists before it folds them. */
private const val SEASONS = 4

/** A season's episodes and facts, loaded when it is picked in the season shelf or the page. */
sealed interface SeasonLoad {
    data object Idle : SeasonLoad
    data object Loading : SeasonLoad
    data class Failed(val message: String) : SeasonLoad
    data class Ready(val page: io.github.lgpy.tabbyfin.bridge.SeasonPage) : SeasonLoad
}