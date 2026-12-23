package io.github.lgpy.tabbyfin.pages

import io.github.lgpy.tabbyfin.ui.tv
import android.content.Context
import io.github.lgpy.tabbyfin.topRoom
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.wide
import androidx.compose.ui.Alignment
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.Navigator
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Route
import io.github.lgpy.tabbyfin.Signed
import io.github.lgpy.tabbyfin.bridge.DeviceChange
import io.github.lgpy.tabbyfin.bridge.DeviceSettings
import io.github.lgpy.tabbyfin.pages.settings.SettingsControllers
import io.github.lgpy.tabbyfin.pages.settings.SettingsSearch
import io.github.lgpy.tabbyfin.pages.settings.SettingsSearchField
import io.github.lgpy.tabbyfin.pages.settings.SettingsSection
import io.github.lgpy.tabbyfin.pages.settings.SettingsSectionHeading
import io.github.lgpy.tabbyfin.pages.settings.SettingsStore
import io.github.lgpy.tabbyfin.pages.settings.SectionEntry
import io.github.lgpy.tabbyfin.pages.settings.SettingsTopBar
import io.github.lgpy.tabbyfin.pages.settings.StoreOverline
import io.github.lgpy.tabbyfin.pages.settings.aboutItems
import io.github.lgpy.tabbyfin.pages.settings.accountItems
import io.github.lgpy.tabbyfin.pages.settings.appearanceItems
import io.github.lgpy.tabbyfin.pages.settings.downloadsItems
import io.github.lgpy.tabbyfin.pages.settings.homeItems
import io.github.lgpy.tabbyfin.pages.settings.introSkipperItems
import io.github.lgpy.tabbyfin.pages.settings.languageItems
import io.github.lgpy.tabbyfin.pages.settings.playbackItems
import io.github.lgpy.tabbyfin.pages.settings.rememberDeviceSave
import io.github.lgpy.tabbyfin.pages.settings.rememberDeviceSettings
import io.github.lgpy.tabbyfin.pages.settings.rememberSettingsControllers
import io.github.lgpy.tabbyfin.pages.settings.settingsRowSpecs
import io.github.lgpy.tabbyfin.pages.settings.storageItems
import io.github.lgpy.tabbyfin.pages.settings.subtitleSyncItems
import io.github.lgpy.tabbyfin.pages.settings.subtitlesItems
import io.github.lgpy.tabbyfin.pages.settings.trackLanguageItems
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.pageEnd
import kotlinx.coroutines.launch

/** Settings: the list of sections, or one section's own page. */
@Composable
fun SettingsPage(section: String?) {
    val navigator = LocalNavigator.current
    val target = remember(section) { SettingsSection.fromKey(section) }
    if (wide) {
        WideSettings(navigator, target ?: SettingsSection.entries.first())
    } else if (section == null || target == null) {
        SettingsListPage(navigator)
    } else {
        SettingsSectionPage(navigator, target)
    }
}

@Composable
private fun SettingsScaffold(
    title: String,
    onBack: () -> Unit,
    onSearch: (() -> Unit)?,
    content: @Composable () -> Unit,
) {
    Column(Modifier.fillMaxSize()) {
        SettingsTopBar(title, onBack, onSearch)
        Box(Modifier.weight(1f).fillMaxWidth()) { content() }
    }
}

@Composable
private fun SettingsListPage(navigator: Navigator) {
    val signed = LocalSigned.current
    val context = LocalContext.current
    val settings = rememberDeviceSettings()
    var query by rememberSaveable { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    val listState = rememberLazyListState()
    val scope = rememberCoroutineScope()
    var wantFocus by remember { mutableStateOf(false) }
    val activeQuery = SettingsSearch.active(query)
    val specs = remember { settingsRowSpecs() }
    val found: List<SettingsSection> = if (activeQuery) {
        remember(context, query) { io.github.lgpy.tabbyfin.pages.settings.searchSections(context, query, specs) }
    } else {
        emptyList()
    }
    val active = remember(found) { found.toSet() }
    val controllers = rememberSettingsControllers(signed, active, settings)
    val save = rememberDeviceSave()
    val bottom = pageEnd()
    val title = stringResource(R.string.settings_title)
    val hint = stringResource(R.string.shell_search_page, title.lowercase())
    LaunchedEffect(wantFocus, listState.firstVisibleItemIndex) {
        if (wantFocus && listState.firstVisibleItemIndex <= 2) {
            runCatching { focus.requestFocus() }
            wantFocus = false
        }
    }
    SettingsScaffold(title, { navigator.back() }, onSearch = {
        wantFocus = true
        scope.launch { listState.scrollToItem(0) }
    }) {
        LazyColumn(
            state = listState,
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(start = Side, end = Side, top = 16.dp, bottom = bottom),
        ) {
            item(key = "title") {
                Text(title, style = Type.title)
            }
            item(key = "title-gap") { Spacer(Modifier.height(16.dp)) }
            item(key = "search") {
                SettingsSearchField(query, { query = it }, hint, focusRequester = focus)
            }
            if (activeQuery) {
                if (found.isEmpty()) {
                    item(key = "no-match") {
                        Text(
                            stringResource(R.string.settings_no_match, query.trim()),
                            Modifier.padding(top = 24.dp),
                            color = look.inkMuted,
                            style = Type.base,
                        )
                    }
                } else {
                    for ((index, section) in found.withIndex()) {
                        val firstOfStore = index == 0 || found[index - 1].store != section.store
                        item(key = "heading-${section.key}") {
                            SettingsSectionHeading(
                                section,
                                explain = firstOfStore,
                                saves = controllers.saves,
                                modifier = if (index == 0) Modifier else Modifier.padding(top = 36.dp),
                            )
                        }
                        sectionItems(section, context, query, settings, signed, navigator, controllers, save)
                    }
                }
            } else {
                for ((storeIndex, store) in SettingsStore.entries.withIndex()) {
                    if (storeIndex > 0) item(key = "store-gap-${store.name}") { Spacer(Modifier.height(18.dp)) }
                    item(key = "store-${store.name}") { StoreOverline(store) }
                    val sections = SettingsSection.entries.filter { it.store == store }
                    for ((index, section) in sections.withIndex()) {
                        item(key = "entry-${section.key}") {
                            SectionEntry(section, last = index == sections.lastIndex) {
                                navigator.open(Route.Settings(section.key))
                            }
                        }
                    }
                }
            }
            item(key = "end-gap") { Spacer(Modifier.height(16.dp)) }
        }
    }
}

/** With a tablet's room, the sections are a menu beside the one that's open. */
@Composable
private fun WideSettings(navigator: Navigator, first: SettingsSection) {
    val signed = LocalSigned.current
    val context = LocalContext.current
    val settings = rememberDeviceSettings()
    var query by rememberSaveable { mutableStateOf("") }
    var key by rememberSaveable { mutableStateOf(first.key) }
    val open = SettingsSection.fromKey(key) ?: first
    val specs = remember { settingsRowSpecs() }
    val searching = SettingsSearch.active(query)
    val found = if (searching) {
        remember(context, query) { io.github.lgpy.tabbyfin.pages.settings.searchSections(context, query, specs) }
    } else {
        listOf(open)
    }
    val controllers = rememberSettingsControllers(signed, remember(found) { found.toSet() }, settings)
    val save = rememberDeviceSave()
    val title = stringResource(R.string.settings_title)
    val top = topRoom() + 8.dp
    val bottom = pageEnd()
    val rows = rememberLazyListState()
    val onTv = tv
    LaunchedEffect(key) { rows.scrollToItem(0) }
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
        Row(
            Modifier.widthIn(max = 1116.dp).fillMaxSize().padding(horizontal = Side),
            horizontalArrangement = Arrangement.spacedBy(28.dp),
        ) {
            LazyColumn(Modifier.width(248.dp), contentPadding = PaddingValues(top = top, bottom = bottom)) {
                item(key = "title") { Text(title, Modifier.padding(bottom = 16.dp), style = Type.title) }
                item(key = "search") {
                    SettingsSearchField(query, { query = it }, stringResource(R.string.shell_search_page, title.lowercase()))
                }
                for (store in SettingsStore.entries) {
                    item(key = "store-${store.name}") { StoreOverline(store, Modifier.padding(top = 12.dp)) }
                    items(SettingsSection.entries.filter { it.store == store && !(onTv && it == SettingsSection.Downloads) }, key = { it.key }) { section ->
                        ListRow(
                            stringResource(section.title),
                            { query = ""; key = section.key },
                            icon = section.icon,
                            chosen = !searching && section == open,
                        )
                    }
                }
            }
            LazyColumn(
                Modifier.weight(1f),
                state = rows,
                contentPadding = PaddingValues(top = top, bottom = bottom),
            ) {
                if (found.isEmpty()) {
                    item(key = "no-match") {
                        Text(stringResource(R.string.settings_no_match, query.trim()), color = look.inkMuted, style = Type.base)
                    }
                }
                for ((index, section) in found.withIndex()) {
                    item(key = "heading-${section.key}") {
                        SettingsSectionHeading(
                            section,
                            explain = section.isFirstOfStore || (searching && (index == 0 || found[index - 1].store != section.store)),
                            saves = controllers.saves,
                            modifier = if (index == 0) Modifier else Modifier.padding(top = 36.dp),
                        )
                    }
                    sectionItems(section, context, if (searching) query else "", settings, signed, navigator, controllers, save)
                }
            }
        }
    }
}

@Composable
private fun SettingsSectionPage(navigator: Navigator, section: SettingsSection) {
    val signed = LocalSigned.current
    val context = LocalContext.current
    val settings = rememberDeviceSettings()
    val active = remember(section) { setOf(section) }
    val controllers = rememberSettingsControllers(signed, active, settings)
    val save = rememberDeviceSave()
    val bottom = pageEnd()
    SettingsScaffold(
        stringResource(section.title),
        { navigator.back() },
        onSearch = { navigator.open(Route.Search) },
    ) {
        LazyColumn(
            Modifier.fillMaxSize(),
            contentPadding = PaddingValues(start = Side, end = Side, top = 16.dp, bottom = bottom),
        ) {
            item(key = "heading") {
                SettingsSectionHeading(section, explain = section.isFirstOfStore, saves = controllers.saves)
            }
            sectionItems(section, context, "", settings, signed, navigator, controllers, save)
            item(key = "end-gap") { Spacer(Modifier.height(16.dp)) }
        }
    }
}

private fun LazyListScope.sectionItems(
    section: SettingsSection,
    context: Context,
    query: String,
    settings: DeviceSettings,
    signed: Signed,
    navigator: Navigator,
    controllers: SettingsControllers,
    save: (DeviceChange) -> Unit,
) {
    when (section) {
        SettingsSection.Appearance -> appearanceItems(context, query, settings, save)
        SettingsSection.Home -> homeItems(context, query, settings, controllers, save)
        SettingsSection.Playback -> playbackItems(context, query, settings, save)
        SettingsSection.TrackLanguages -> trackLanguageItems(context, query, controllers, save, navigator)
        SettingsSection.Subtitles -> subtitlesItems(context, query, settings, save)
        SettingsSection.Downloads -> downloadsItems(context, query, settings, save)
        SettingsSection.Storage -> storageItems(context, query, signed, controllers)
        SettingsSection.About -> aboutItems(context, query, settings, save)
        SettingsSection.SubtitleSync -> subtitleSyncItems(context, query, settings, controllers, save)
        SettingsSection.IntroSkipper -> introSkipperItems(context, query, settings, controllers, save)
        SettingsSection.Account -> accountItems(context, query, controllers)
        SettingsSection.Languages -> languageItems(context, query, signed, controllers)
    }
}
