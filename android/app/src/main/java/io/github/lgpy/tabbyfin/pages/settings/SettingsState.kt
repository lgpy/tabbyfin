package io.github.lgpy.tabbyfin.pages.settings

import android.app.LocaleManager
import android.content.Context
import android.content.ContextWrapper
import android.content.res.AssetManager
import android.content.res.Configuration
import android.content.res.Resources
import android.os.Build
import android.os.LocaleList
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.Signed
import io.github.lgpy.tabbyfin.bridge.AccountInfo
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.DeviceChange
import io.github.lgpy.tabbyfin.bridge.DeviceSettings
import io.github.lgpy.tabbyfin.bridge.HomeLibrary
import io.github.lgpy.tabbyfin.bridge.IntroSkipperStatus
import io.github.lgpy.tabbyfin.bridge.ServerChange
import io.github.lgpy.tabbyfin.bridge.ServerLanguageSettings
import io.github.lgpy.tabbyfin.bridge.ServerSaveState
import io.github.lgpy.tabbyfin.bridge.SettingsLanguage
import io.github.lgpy.tabbyfin.bridge.StorageInfo
import io.github.lgpy.tabbyfin.bridge.SubtitleSyncStatus
import io.github.lgpy.tabbyfin.bridge.TrackLanguageSettings
import io.github.lgpy.tabbyfin.bridge.deviceSettings as loadDeviceSettings
import io.github.lgpy.tabbyfin.bridge.systemInterfaceLanguage
import io.github.lgpy.tabbyfin.bridge.trackLanguageSettings as loadTrackLanguageSettings
import io.github.lgpy.tabbyfin.words
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The device settings as last saved or read. Themed and every Settings row read this one state. */
private val initialSettings: DeviceSettings by lazy { loadDeviceSettings() }
private val savedSettings = mutableStateOf<DeviceSettings?>(null)

fun deviceSettingsNow(): DeviceSettings = savedSettings.value ?: initialSettings

@Composable
fun rememberDeviceSettings(): DeviceSettings = savedSettings.value ?: initialSettings

fun updateDeviceSettings(settings: DeviceSettings) {
    savedSettings.value = settings
}

/** The chosen interface language's Android tag. */
val SettingsLanguage.tag: String
    get() = when (this) {
        SettingsLanguage.ENGLISH -> "en"
        SettingsLanguage.PORTUGUESE_PORTUGAL -> "pt-PT"
        SettingsLanguage.SPANISH -> "es"
    }

/** The language's name in itself, as the picker lists it. */
val SettingsLanguage.nativeName: String
    get() = when (this) {
        SettingsLanguage.ENGLISH -> "English"
        SettingsLanguage.PORTUGUESE_PORTUGAL -> "Português (Portugal)"
        SettingsLanguage.SPANISH -> "Español"
    }

/** The phone's own locale tags, not the app's chosen locale. */
fun systemLocaleTags(context: Context, configuration: Configuration): List<String> {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        val manager = context.getSystemService(LocaleManager::class.java)
        val locales = manager?.systemLocales
        if (locales != null && !locales.isEmpty()) {
            return (0 until locales.size()).map { locales[it].toLanguageTag() }
        }
    }
    // The app's own wrapper context is in the chosen interface language; the application's
    // resources below 33 are still the phone's own.
    val application = context.applicationContext ?: context
    val locales = application.resources.configuration.locales
    if (locales.size() == 0) {
        return (0 until configuration.locales.size()).map { configuration.locales[it].toLanguageTag() }
    }
    return (0 until locales.size()).map { locales[it].toLanguageTag() }
}

/** The phone's interface language, resolved through the core's one rule. */
@Composable
fun rememberSystemLanguage(): SettingsLanguage {
    val context = LocalContext.current
    val configuration = LocalConfiguration.current
    return remember(context, configuration) {
        systemInterfaceLanguage(systemLocaleTags(context, configuration))
    }
}

/** Makes Android's per-app locale follow [language] on 33 and newer. Below 33 the shell wraps
 * its context with the chosen locale instead. */
fun applyApplicationLocales(context: Context, language: SettingsLanguage?) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
    val manager = context.getSystemService(LocaleManager::class.java) ?: return
    val wanted = if (language == null) LocaleList.getEmptyLocaleList() else LocaleList.forLanguageTags(language.tag)
    if (manager.applicationLocales != wanted) manager.setApplicationLocales(wanted)
}

/** A context whose resources are in [language], so strings redraw at once on every API. */
fun localizedContext(context: Context, screen: Configuration, language: SettingsLanguage): Context =
    Localized(context, localizedConfiguration(screen, language))

/** [base] with other resources. It wraps it, so the activity can still be found from it. */
private class Localized(base: Context, configuration: Configuration) : ContextWrapper(base) {
    private val localized = base.createConfigurationContext(configuration)

    override fun getResources(): Resources = localized.resources

    override fun getAssets(): AssetManager = localized.assets
}

/** The same configuration localized for [language], for LocalConfiguration. */
fun localizedConfiguration(screen: Configuration, language: SettingsLanguage): Configuration {
    val configuration = Configuration(screen)
    configuration.setLocale(java.util.Locale.forLanguageTag(language.tag))
    return configuration
}

/** Saves a device setting and hands the updated snapshot to every reader. */
@Composable
fun rememberDeviceSave(): (DeviceChange) -> Unit {
    val signed = LocalSigned.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    return remember(scope, signed) {
        { change ->
            scope.launch {
                try {
                    updateDeviceSettings(signed.live.changeDeviceSetting(change))
                } catch (problem: BridgeException) {
                    signed.say(problem.words(context))
                }
            }
        }
    }
}

/** The film and TV libraries Home's switches cover. */
class HomeState {
    var libraries by mutableStateOf<List<HomeLibrary>>(emptyList())
    var loaded by mutableStateOf(false)
}

@Composable
fun rememberHomeState(signed: Signed, active: Boolean): HomeState {
    val state = remember(signed) { HomeState() }
    LaunchedEffect(signed, active) {
        if (!active || state.loaded) return@LaunchedEffect
        state.libraries = try {
            signed.live.homeLibraries()
        } catch (_: BridgeException) {
            emptyList()
        }
        state.loaded = true
    }
    return state
}

class AccountState {
    var info by mutableStateOf<AccountInfo?>(null)
    var loaded by mutableStateOf(false)
}

@Composable
fun rememberAccountState(signed: Signed, active: Boolean): AccountState {
    val state = remember(signed) { AccountState() }
    LaunchedEffect(signed, active) {
        if (!active || state.loaded) return@LaunchedEffect
        state.info = try {
            signed.live.accountInfo()
        } catch (_: BridgeException) {
            null
        }
        state.loaded = true
    }
    return state
}

class TrackDetailState {
    var detail by mutableStateOf<String?>(null)
}

@Composable
fun rememberTrackDetail(signed: Signed, active: Boolean): TrackDetailState {
    val state = remember(signed) { TrackDetailState() }
    LaunchedEffect(signed, active) {
        if (active && state.detail == null) {
            state.detail = try {
                signed.live.serverTrackDetail()
            } catch (_: BridgeException) {
                ""
            }
        }
    }
    return state
}

class StorageState {
    var info by mutableStateOf<StorageInfo?>(null)
    var busy by mutableStateOf(false)
    var reload by mutableIntStateOf(0)
}

@Composable
fun rememberStorageState(signed: Signed, active: Boolean): StorageState {
    val state = remember(signed) { StorageState() }
    LaunchedEffect(signed, active, state.reload) {
        if (!active) return@LaunchedEffect
        state.info = try {
            signed.live.storageInfo()
        } catch (_: BridgeException) {
            null
        }
    }
    return state
}

class IntegrationCheck<T> {
    var status by mutableStateOf<T?>(null)
    var checking by mutableStateOf(false)
    var generation by mutableIntStateOf(0)
}

@Composable
fun rememberSubtitleSyncCheck(signed: Signed, active: Boolean): IntegrationCheck<SubtitleSyncStatus> {
    val state = remember(signed) { IntegrationCheck<SubtitleSyncStatus>() }
    LaunchedEffect(signed, active, state.generation) {
        if (!active) return@LaunchedEffect
        state.checking = true
        state.status = null
        state.status = try {
            signed.live.checkSubtitleSync()
        } catch (_: BridgeException) {
            SubtitleSyncStatus.FAILED
        }
        state.checking = false
    }
    return state
}

@Composable
fun rememberIntroSkipperCheck(signed: Signed, active: Boolean): IntegrationCheck<IntroSkipperStatus> {
    val state = remember(signed) { IntegrationCheck<IntroSkipperStatus>() }
    LaunchedEffect(signed, active, state.generation) {
        if (!active) return@LaunchedEffect
        state.checking = true
        state.status = null
        state.status = try {
            signed.live.checkIntroSkipper()
        } catch (_: BridgeException) {
            IntroSkipperStatus.FAILED
        }
        state.checking = false
    }
    return state
}

class ServerSavesState {
    var value by mutableStateOf<ServerSaveState?>(null)
    var baseSaved by mutableIntStateOf(-1)
}

@Composable
fun rememberServerSaves(signed: Signed, active: Boolean): ServerSavesState {
    val state = remember(signed) { ServerSavesState() }
    LaunchedEffect(signed, active) {
        if (!active) return@LaunchedEffect
        while (true) {
            val current = try {
                signed.live.serverSaveState()
            } catch (_: BridgeException) {
                break
            }
            if (state.baseSaved < 0) state.baseSaved = current.saved.toInt()
            state.value = current
            delay(250)
        }
    }
    return state
}

class ServerLanguageState {
    var data by mutableStateOf<ServerLanguageSettings?>(null)
    var failed by mutableStateOf(false)
    var loading by mutableStateOf(false)
    var reload by mutableIntStateOf(0)
    var seenFailed by mutableIntStateOf(-1)
}

fun ServerLanguageState.applyChange(change: ServerChange) {
    val current = data ?: return
    data = when (change) {
        is ServerChange.AudioLanguage -> current.copy(audioLanguage = change.code)
        is ServerChange.PlayDefaultAudio -> current.copy(playDefaultAudio = change.on)
        is ServerChange.RememberAudio -> current.copy(rememberAudio = change.on)
        is ServerChange.SubtitleLanguage -> current.copy(subtitleLanguage = change.code)
        is ServerChange.SubtitleMode -> current.copy(subtitleMode = change.mode)
        is ServerChange.RememberSubtitles -> current.copy(rememberSubtitles = change.on)
    }
}

@Composable
fun rememberServerLanguageState(
    signed: Signed,
    active: Boolean,
    saves: ServerSavesState,
): ServerLanguageState {
    val state = remember(signed) { ServerLanguageState() }
    LaunchedEffect(signed, active, state.reload) {
        if (!active) return@LaunchedEffect
        state.loading = true
        state.failed = false
        try {
            while (true) {
                if (!signed.live.serverSaveState().busy) break
                delay(100)
            }
            state.data = signed.live.serverLanguageSettings()
            state.failed = false
            if (state.seenFailed < 0) state.seenFailed = saves.value?.failed?.toInt() ?: 0
        } catch (_: BridgeException) {
            state.data = null
            state.failed = true
        } finally {
            state.loading = false
        }
    }
    LaunchedEffect(active, saves.value?.failed) {
        if (!active) return@LaunchedEffect
        val failed = saves.value?.failed?.toInt() ?: return@LaunchedEffect
        if (state.seenFailed < 0) {
            state.seenFailed = failed
        } else if (failed > state.seenFailed) {
            state.seenFailed = failed
            state.data = null
            state.reload++
        }
    }
    return state
}

class SettingsControllers(
    val home: HomeState,
    val trackDetail: TrackDetailState,
    val subtitleSync: IntegrationCheck<SubtitleSyncStatus>,
    val introSkipper: IntegrationCheck<IntroSkipperStatus>,
    val saves: ServerSavesState,
    val serverLanguages: ServerLanguageState,
    val account: AccountState,
    val storage: StorageState,
    val watched: WatchedState,
    val trackLanguages: TrackLanguageSettings?,
)

@Composable
fun rememberSettingsControllers(
    signed: Signed,
    active: Set<SettingsSection>,
    settings: DeviceSettings,
): SettingsControllers {
    val home = rememberHomeState(signed, SettingsSection.Home in active)
    val trackDetail = rememberTrackDetail(signed, SettingsSection.TrackLanguages in active)
    val subtitleSync = rememberSubtitleSyncCheck(signed, SettingsSection.SubtitleSync in active)
    val introSkipper = rememberIntroSkipperCheck(signed, SettingsSection.IntroSkipper in active)
    val serverActive = active.any { it.store == SettingsStore.Server }
    val saves = rememberServerSaves(signed, serverActive)
    val languages = rememberServerLanguageState(signed, SettingsSection.Languages in active, saves)
    val account = rememberAccountState(
        signed,
        SettingsSection.Account in active || SettingsSection.IntroSkipper in active,
    )
    val storage = rememberStorageState(signed, SettingsSection.Storage in active)
    val watched = rememberWatchedState(signed, SettingsSection.Picks in active)
    val trackActive = SettingsSection.TrackLanguages in active
    val trackLanguages = remember(settings, trackActive) {
        if (trackActive) loadTrackLanguageSettings() else null
    }
    return SettingsControllers(
        home,
        trackDetail,
        subtitleSync,
        introSkipper,
        saves,
        languages,
        account,
        storage,
        watched,
        trackLanguages,
    )
}
