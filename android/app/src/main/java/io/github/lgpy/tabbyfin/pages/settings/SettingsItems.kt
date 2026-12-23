package io.github.lgpy.tabbyfin.pages.settings

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import coil3.SingletonImageLoader
import androidx.compose.ui.unit.sp
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Route
import io.github.lgpy.tabbyfin.bridge.DeviceChange
import io.github.lgpy.tabbyfin.bridge.DeviceSettings
import io.github.lgpy.tabbyfin.bridge.HomeLibrary
import io.github.lgpy.tabbyfin.bridge.IntroSkipperStatus
import io.github.lgpy.tabbyfin.bridge.ServerChange
import io.github.lgpy.tabbyfin.bridge.ServerLanguageChoice
import io.github.lgpy.tabbyfin.bridge.ServerLanguageSettings
import io.github.lgpy.tabbyfin.bridge.SettingsLanguage
import io.github.lgpy.tabbyfin.bridge.SettingsPlayer
import io.github.lgpy.tabbyfin.bridge.SettingsSegmentKind
import io.github.lgpy.tabbyfin.bridge.SettingsSkipAction
import io.github.lgpy.tabbyfin.bridge.SettingsSubtitleColor
import io.github.lgpy.tabbyfin.bridge.SettingsSubtitleMode
import io.github.lgpy.tabbyfin.bridge.SettingsSubtitleStyle
import io.github.lgpy.tabbyfin.bridge.SettingsTheme
import io.github.lgpy.tabbyfin.bridge.SubtitleSyncStatus
import io.github.lgpy.tabbyfin.bridge.appVersion
import io.github.lgpy.tabbyfin.bridge.downloadsFolder
import io.github.lgpy.tabbyfin.bridge.openLogsFolder
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Hairline
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.ListSheet
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Spinner
import io.github.lgpy.tabbyfin.ui.Themed
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.Look
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.words
import java.util.Locale
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Adds a row for a known spec when the search shows it, with a stable key. */
internal fun LazyListScope.rowItem(
    section: SettingsSection,
    label: Int,
    context: Context,
    query: String,
    content: @Composable () -> Unit,
) {
    val spec = rowSpec(section, label)
    if (spec != null && !SettingsSearch.shows(context, spec, query)) return
    item(key = "${section.key}-$label") { content() }
}

private fun wordsRes(section: SettingsSection, label: Int): Int? = rowSpec(section, label)?.words

@Composable
internal fun <T> PickerSetting(
    section: SettingsSection,
    label: Int,
    value: String,
    current: T,
    choices: List<SettingsChoice<T>>,
    reset: Boolean = false,
    onPick: (T) -> Unit,
    onReset: (() -> Unit)? = null,
) {
    var open by remember { mutableStateOf(false) }
    val labelText = stringResource(label)
    val words = wordsRes(section, label)?.let { stringResource(it) }
    SettingPickerRow(
        labelText,
        value,
        words = words,
        reset = reset,
        onReset = onReset,
        onPick = { open = true },
    )
    if (open) {
        ChoiceSheet(labelText, choices, current, onPick, { open = false })
    }
}

@Composable
internal fun SwitchSetting(
    section: SettingsSection,
    label: Int,
    checked: Boolean,
    onChange: (Boolean) -> Unit,
    reset: Boolean = false,
    onReset: (() -> Unit)? = null,
) {
    val labelText = stringResource(label)
    val words = wordsRes(section, label)?.let { stringResource(it) }
    SettingSwitchRow(labelText, checked, onChange, words = words, reset = reset, onReset = onReset)
}

private fun Locale.forContext(context: Context): Locale =
    context.resources.configuration.locales.takeIf { it.size() > 0 }?.get(0) ?: Locale.getDefault()

private fun speedText(value: Double, context: Context): String {
    val locale = Locale.getDefault().forContext(context)
    val number = String.format(locale, "%.2f", value).trimEnd('0').trimEnd('.')
    return "${number}x"
}

private fun themeLabel(context: Context, theme: SettingsTheme): String = when (theme) {
    SettingsTheme.SYSTEM -> context.getString(R.string.settings_theme_system)
    SettingsTheme.LIGHT -> context.getString(R.string.settings_theme_light)
    SettingsTheme.DARK -> context.getString(R.string.settings_theme_dark)
}

private fun colorLabel(context: Context, color: SettingsSubtitleColor): String = when (color) {
    SettingsSubtitleColor.WHITE -> context.getString(R.string.settings_color_white)
    SettingsSubtitleColor.YELLOW -> context.getString(R.string.settings_color_yellow)
}

private fun styleLabel(context: Context, style: SettingsSubtitleStyle): String = when (style) {
    SettingsSubtitleStyle.OUTLINE -> context.getString(R.string.settings_style_outline)
    SettingsSubtitleStyle.BOX -> context.getString(R.string.settings_style_box)
}

internal fun modeLabel(context: Context, mode: SettingsSubtitleMode): String = when (mode) {
    SettingsSubtitleMode.DEFAULT -> context.getString(R.string.settings_mode_default)
    SettingsSubtitleMode.SMART -> context.getString(R.string.settings_mode_smart)
    SettingsSubtitleMode.ONLY_FORCED -> context.getString(R.string.settings_mode_only_forced)
    SettingsSubtitleMode.ALWAYS -> context.getString(R.string.settings_mode_always)
    SettingsSubtitleMode.OFF -> context.getString(R.string.settings_mode_none)
}

internal fun skipLabel(context: Context, action: SettingsSkipAction): String = when (action) {
    SettingsSkipAction.ASK -> context.getString(R.string.settings_skip_ask)
    SettingsSkipAction.SKIP -> context.getString(R.string.settings_skip_skip)
    SettingsSkipAction.OFF -> context.getString(R.string.settings_skip_off)
}

internal fun segmentLabel(kind: SettingsSegmentKind): Int = when (kind) {
    SettingsSegmentKind.INTRO -> R.string.settings_skip_intro
    SettingsSegmentKind.RECAP -> R.string.settings_skip_recap
    SettingsSegmentKind.PREVIEW -> R.string.settings_skip_preview
    SettingsSegmentKind.COMMERCIAL -> R.string.settings_skip_commercial
    SettingsSegmentKind.OUTRO -> R.string.settings_skip_credits
}

private fun positionLabel(context: Context, position: Int): String =
    if (position >= 100) {
        context.getString(R.string.settings_subtitle_position_bottom)
    } else {
        context.getString(R.string.settings_subtitle_position_raised, 100 - position)
    }

internal fun LazyListScope.appearanceItems(
    context: Context,
    query: String,
    settings: DeviceSettings,
    save: (DeviceChange) -> Unit,
) {
    rowItem(SettingsSection.Appearance, R.string.settings_theme, context, query) {
        val choices = listOf(
            SettingsChoice(SettingsTheme.SYSTEM, themeLabel(context, SettingsTheme.SYSTEM)),
            SettingsChoice(SettingsTheme.LIGHT, themeLabel(context, SettingsTheme.LIGHT)),
            SettingsChoice(SettingsTheme.DARK, themeLabel(context, SettingsTheme.DARK)),
        )
        PickerSetting(
            SettingsSection.Appearance,
            R.string.settings_theme,
            themeLabel(context, settings.theme),
            settings.theme,
            choices,
            reset = settings.themeReset,
            onPick = { save(DeviceChange.Theme(it)) },
            onReset = { save(DeviceChange.Theme(null)) },
        )
    }
    rowItem(SettingsSection.Appearance, R.string.settings_text_size, context, query) {
        val systemScale = (LocalConfiguration.current.fontScale * 100).roundToInt()
        val systemLabel = stringResource(R.string.settings_text_size_system, systemScale)
        val choices = buildList {
            add(SettingsChoice<Int?>(null, systemLabel))
            settings.textSizes.forEach { add(SettingsChoice<Int?>(it.toInt(), "${it.toInt()}%")) }
        }
        val value = settings.textSize?.let { "${it.toInt()}%" } ?: systemLabel
        PickerSetting(
            SettingsSection.Appearance,
            R.string.settings_text_size,
            value,
            settings.textSize?.toInt(),
            choices,
            reset = settings.textSizeReset,
            onPick = { save(DeviceChange.TextSize(percent = it?.toUShort())) },
            onReset = { save(DeviceChange.TextSize(percent = null)) },
        )
    }
    rowItem(SettingsSection.Appearance, R.string.settings_animations, context, query) {
        SwitchSetting(
            SettingsSection.Appearance,
            R.string.settings_animations,
            settings.animations,
            { save(DeviceChange.Animations(on = it)) },
            reset = settings.animationsReset,
            onReset = { save(DeviceChange.Animations(on = null)) },
        )
    }
    rowItem(SettingsSection.Appearance, R.string.settings_spoilers, context, query) {
        SwitchSetting(
            SettingsSection.Appearance,
            R.string.settings_spoilers,
            settings.hideSpoilers,
            { save(DeviceChange.HideSpoilers(on = it)) },
            reset = settings.hideSpoilersReset,
            onReset = { save(DeviceChange.HideSpoilers(on = null)) },
        )
    }
    rowItem(SettingsSection.Appearance, R.string.settings_language, context, query) {
        val system = rememberSystemLanguage()
        val systemLabel = stringResource(R.string.settings_language_system, system.nativeName)
        val choices = buildList {
            add(SettingsChoice<SettingsLanguage?>(null, systemLabel))
            SettingsLanguage.entries.forEach { add(SettingsChoice<SettingsLanguage?>(it, it.nativeName)) }
        }
        val value = settings.language?.nativeName ?: systemLabel
        PickerSetting(
            SettingsSection.Appearance,
            R.string.settings_language,
            value,
            settings.language,
            choices,
            reset = settings.languageReset,
            onPick = { save(DeviceChange.Language(language = it, system = system)) },
            onReset = { save(DeviceChange.Language(language = null, system = system)) },
        )
    }
}

internal fun LazyListScope.playbackItems(
    context: Context,
    query: String,
    settings: DeviceSettings,
    save: (DeviceChange) -> Unit,
) {
    rowItem(SettingsSection.Playback, R.string.settings_autoplay, context, query) {
        SwitchSetting(
            SettingsSection.Playback,
            R.string.settings_autoplay,
            settings.autoplayNextEpisode,
            { save(DeviceChange.AutoplayNextEpisode(on = it)) },
            reset = settings.autoplayNextEpisodeReset,
            onReset = { save(DeviceChange.AutoplayNextEpisode(on = null)) },
        )
    }
    rowItem(SettingsSection.Playback, R.string.settings_seek_step, context, query) {
        val choices = settings.seekSteps.map { SettingsChoice(it.toInt(), "${it.toInt()} s") }
        PickerSetting(
            SettingsSection.Playback,
            R.string.settings_seek_step,
            "${settings.seekStep.toInt()} s",
            settings.seekStep.toInt(),
            choices,
            reset = settings.seekStepReset,
            onPick = { save(DeviceChange.SeekStep(seconds = it.toUInt())) },
            onReset = { save(DeviceChange.SeekStep(seconds = null)) },
        )
    }
    rowItem(SettingsSection.Playback, R.string.settings_default_speed, context, query) {
        val current = settings.speeds.indexOfFirst { it == settings.defaultSpeed }.takeIf { it >= 0 } ?: 0
        val choices = settings.speeds.mapIndexed { index, speed -> SettingsChoice(index, speedText(speed, context)) }
        PickerSetting(
            SettingsSection.Playback,
            R.string.settings_default_speed,
            speedText(settings.defaultSpeed, context),
            current,
            choices,
            reset = settings.defaultSpeedReset,
            onPick = { save(DeviceChange.DefaultSpeed(speed = settings.speeds[it])) },
            onReset = { save(DeviceChange.DefaultSpeed(speed = null)) },
        )
    }
    rowItem(SettingsSection.Playback, R.string.settings_bitrate, context, query) {
        val measured = stringResource(R.string.settings_bitrate_auto_measured)
        val unlimited = stringResource(R.string.settings_bitrate_unlimited)
        val choices = listOf(SettingsChoice(-1, measured)) + settings.bitrates.map { mbps ->
            SettingsChoice(mbps, if (mbps == 0) unlimited else "$mbps Mbit/s")
        }
        val value = when (settings.streamingBitrate) {
            -1 -> measured
            0 -> unlimited
            else -> "${settings.streamingBitrate} Mbit/s"
        }
        PickerSetting(
            SettingsSection.Playback,
            R.string.settings_bitrate,
            value,
            settings.streamingBitrate,
            choices,
            reset = settings.streamingBitrateReset,
            onPick = { save(DeviceChange.MaxBitrate(mbps = it)) },
            onReset = { save(DeviceChange.MaxBitrate(mbps = null)) },
        )
    }
    rowItem(SettingsSection.Playback, R.string.settings_cast_bitrate, context, query) {
        val automatic = stringResource(R.string.settings_bitrate_auto)
        val choices = settings.bitrates.map { mbps ->
            SettingsChoice(mbps, if (mbps == 0) automatic else "$mbps Mbit/s")
        }
        val value = if (settings.castBitrate == 0) automatic else "${settings.castBitrate} Mbit/s"
        PickerSetting(
            SettingsSection.Playback,
            R.string.settings_cast_bitrate,
            value,
            settings.castBitrate,
            choices,
            reset = settings.castBitrateReset,
            onPick = { save(DeviceChange.CastBitrate(mbps = it)) },
            onReset = { save(DeviceChange.CastBitrate(mbps = null)) },
        )
    }
    rowItem(SettingsSection.Playback, R.string.settings_hevc, context, query) {
        SwitchSetting(
            SettingsSection.Playback,
            R.string.settings_hevc,
            settings.preferHevc,
            { save(DeviceChange.PreferHevc(on = it)) },
            reset = settings.preferHevcReset,
            onReset = { save(DeviceChange.PreferHevc(on = null)) },
        )
    }
    rowItem(SettingsSection.Playback, R.string.settings_av1, context, query) {
        SwitchSetting(
            SettingsSection.Playback,
            R.string.settings_av1,
            settings.preferAv1,
            { save(DeviceChange.PreferAv1(on = it)) },
            reset = settings.preferAv1Reset,
            onReset = { save(DeviceChange.PreferAv1(on = null)) },
        )
    }
    rowItem(SettingsSection.Playback, R.string.settings_player, context, query) {
        val choices = listOf(
            SettingsChoice(SettingsPlayer.MEDIA3, "Media3"),
            SettingsChoice(SettingsPlayer.MPV, "mpv"),
        )
        PickerSetting(
            SettingsSection.Playback,
            R.string.settings_player,
            if (settings.player == SettingsPlayer.MEDIA3) "Media3" else "mpv",
            settings.player,
            choices,
            reset = settings.playerReset,
            onPick = { save(DeviceChange.Player(player = it)) },
            onReset = { save(DeviceChange.Player(player = null)) },
        )
    }
}

internal fun LazyListScope.subtitlesItems(
    context: Context,
    query: String,
    settings: DeviceSettings,
    save: (DeviceChange) -> Unit,
) {
    rowItem(SettingsSection.Subtitles, R.string.settings_subtitle_color, context, query) {
        val choices = SettingsSubtitleColor.entries.map { SettingsChoice(it, colorLabel(context, it)) }
        PickerSetting(
            SettingsSection.Subtitles,
            R.string.settings_subtitle_color,
            colorLabel(context, settings.subtitleColor),
            settings.subtitleColor,
            choices,
            reset = settings.subtitleColorReset,
            onPick = { save(DeviceChange.SubtitleColor(color = it)) },
            onReset = { save(DeviceChange.SubtitleColor(color = null)) },
        )
    }
    rowItem(SettingsSection.Subtitles, R.string.settings_subtitle_style, context, query) {
        val choices = SettingsSubtitleStyle.entries.map { SettingsChoice(it, styleLabel(context, it)) }
        PickerSetting(
            SettingsSection.Subtitles,
            R.string.settings_subtitle_style,
            styleLabel(context, settings.subtitleStyle),
            settings.subtitleStyle,
            choices,
            reset = settings.subtitleStyleReset,
            onPick = { save(DeviceChange.SubtitleStyle(style = it)) },
            onReset = { save(DeviceChange.SubtitleStyle(style = null)) },
        )
    }
    rowItem(SettingsSection.Subtitles, R.string.settings_subtitle_size, context, query) {
        val choices = settings.subtitleScales.map { scale ->
            SettingsChoice(scale, "${(scale * 100).roundToInt()} %")
        }
        PickerSetting(
            SettingsSection.Subtitles,
            R.string.settings_subtitle_size,
            "${(settings.subtitleScale * 100).roundToInt()} %",
            settings.subtitleScale,
            choices,
            reset = settings.subtitleScaleReset,
            onPick = { save(DeviceChange.SubtitleScale(scale = it)) },
            onReset = { save(DeviceChange.SubtitleScale(scale = null)) },
        )
    }
    rowItem(SettingsSection.Subtitles, R.string.settings_subtitle_position, context, query) {
        val choices = settings.subtitlePositions.map { position ->
            SettingsChoice(position.toUByte(), positionLabel(context, position.toInt()))
        }
        PickerSetting(
            SettingsSection.Subtitles,
            R.string.settings_subtitle_position,
            positionLabel(context, settings.subtitlePosition.toInt()),
            settings.subtitlePosition,
            choices,
            reset = settings.subtitlePositionReset,
            onPick = { save(DeviceChange.SubtitlePosition(position = it)) },
            onReset = { save(DeviceChange.SubtitlePosition(position = null)) },
        )
    }
    if (!SettingsSearch.active(query)) {
        item(key = "subtitles-preview") { SubtitlePreview(settings) }
    }
}

@Composable
private fun SubtitlePreview(settings: DeviceSettings) {
    val outer = look
    val scale = settings.subtitleScale.toFloat().coerceIn(0.5f, 3f)
    Column(Modifier.fillMaxWidth().padding(vertical = 14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(stringResource(R.string.settings_subtitles_preview), color = outer.inkMuted, style = Type.xs)
        Themed(Look.OverVideo) {
            val over = look
            Box(
                Modifier
                    .fillMaxWidth()
                    .height(96.dp)
                    .clip(io.github.lgpy.tabbyfin.ui.Shapes.card)
                    .background(over.backdropBottom)
                    .padding(horizontal = 16.dp),
                contentAlignment = Alignment.BottomCenter,
            ) {
                val color = when (settings.subtitleColor) {
                    SettingsSubtitleColor.WHITE -> over.ink
                    SettingsSubtitleColor.YELLOW -> over.warning
                }
                val style = if (settings.subtitleStyle == SettingsSubtitleStyle.BOX) {
                    Modifier
                        .clip(io.github.lgpy.tabbyfin.ui.Shapes.card)
                        .background(over.surface.copy(alpha = 0.78f))
                        .padding(horizontal = 8.dp, vertical = 2.dp)
                } else {
                    Modifier
                }
                val textStyle = Type.base.copy(
                    fontSize = (Type.base.fontSize.value * scale).sp,
                    lineHeight = (Type.base.lineHeight.value * scale).sp,
                    shadow = if (settings.subtitleStyle == SettingsSubtitleStyle.OUTLINE) {
                        androidx.compose.ui.graphics.Shadow(
                            color = over.backdropTop,
                            offset = androidx.compose.ui.geometry.Offset(0f, 2f),
                            blurRadius = 4f,
                        )
                    } else {
                        null
                    },
                )
                Text(
                    stringResource(R.string.settings_subtitles_preview_sample),
                    Modifier.then(style),
                    color = color,
                    style = textStyle,
                )
            }
        }
        Hairline()
    }
}

internal fun LazyListScope.downloadsItems(
    context: Context,
    query: String,
    settings: DeviceSettings,
    save: (DeviceChange) -> Unit,
) {
    rowItem(SettingsSection.Downloads, R.string.settings_wifi_only, context, query) {
        SwitchSetting(
            SettingsSection.Downloads,
            R.string.settings_wifi_only,
            settings.wifiOnly,
            { save(DeviceChange.WifiOnly(on = it)) },
            reset = settings.wifiOnlyReset,
            onReset = { save(DeviceChange.WifiOnly(on = null)) },
        )
    }
    rowItem(SettingsSection.Downloads, R.string.settings_downloads_folder, context, query) {
        val folder = remember { downloadsFolder() }
        SettingFolderRow(
            stringResource(R.string.settings_downloads_folder),
            stringResource(R.string.settings_downloads_folder_description),
            stringResource(R.string.settings_downloads_folder_detail),
            folder,
        ) {}
    }
}

internal fun LazyListScope.storageItems(
    context: Context,
    query: String,
    signed: io.github.lgpy.tabbyfin.Signed,
    controllers: SettingsControllers,
) {
    val storage = controllers.storage
    rowItem(SettingsSection.Storage, R.string.settings_image_cache, context, query) {
        val scope = rememberCoroutineScope()
        val info = storage.info
        val size = info?.imageCacheSize
        SettingFolderRow(
            stringResource(R.string.settings_image_cache),
            stringResource(R.string.settings_image_cache_description),
            stringResource(R.string.settings_image_cache_detail),
            info?.imageCacheDir.orEmpty(),
            note = size?.let { stringResource(R.string.settings_image_cache_size, it) },
        ) {
            RowButton(
                stringResource(R.string.settings_clear),
                onClick = {
                    scope.launch {
                        storage.busy = true
                        try {
                            val pictures = SingletonImageLoader.get(context)
                            pictures.memoryCache?.clear()
                            withContext(Dispatchers.IO) { pictures.diskCache?.clear() }
                            signed.live.clearImageCache()
                            storage.reload++
                        } catch (problem: io.github.lgpy.tabbyfin.bridge.BridgeException) {
                            signed.say(problem.words(context))
                        } finally {
                            storage.busy = false
                        }
                    }
                },
                enabled = !storage.busy,
                busy = storage.busy,
            )
        }
    }
    rowItem(SettingsSection.Storage, R.string.settings_logs, context, query) {
        val scope = rememberCoroutineScope()
        SettingFolderRow(
            stringResource(R.string.settings_logs),
            stringResource(R.string.settings_logs_description),
            stringResource(R.string.settings_logs_detail),
            storage.info?.logsDir.orEmpty(),
        ) {
            RowButton(
                stringResource(R.string.settings_open_folder),
                onClick = {
                    scope.launch {
                        storage.busy = true
                        try {
                            withContext(Dispatchers.IO) { openLogsFolder() }
                        } catch (problem: io.github.lgpy.tabbyfin.bridge.BridgeException) {
                            signed.say(problem.words(context))
                        } finally {
                            storage.busy = false
                        }
                    }
                },
                enabled = !storage.busy,
            )
        }
    }
}

internal fun LazyListScope.aboutItems(
    context: Context,
    query: String,
    settings: DeviceSettings,
    save: (DeviceChange) -> Unit,
) {
    rowItem(SettingsSection.About, R.string.settings_version, context, query) {
        SettingInfoRow(stringResource(R.string.settings_version), appVersion())
    }
    rowItem(SettingsSection.About, R.string.settings_check_for_updates, context, query) {
        SwitchSetting(
            SettingsSection.About,
            R.string.settings_check_for_updates,
            settings.checkForUpdates,
            { save(DeviceChange.CheckForUpdates(on = it)) },
            reset = settings.checkForUpdatesReset,
            onReset = { save(DeviceChange.CheckForUpdates(on = null)) },
        )
    }
    rowItem(SettingsSection.About, R.string.settings_licences, context, query) {
        var open by remember { mutableStateOf(false) }
        SettingActionRow(
            stringResource(R.string.settings_licences),
            stringResource(R.string.settings_licences_description),
        ) { open = true }
        if (open) {
            val version = appVersion()
            ListSheet(stringResource(R.string.settings_licences), { open = false }) {
                item("app") {
                    Text(
                        stringResource(R.string.settings_licences_app, version),
                        Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                        color = look.ink,
                        style = Type.sm,
                    )
                }
                item("mpv") {
                    Text(
                        stringResource(R.string.settings_licences_mpv),
                        Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                        color = look.inkMuted,
                        style = Type.sm,
                    )
                }
                item("ui") {
                    Text(
                        stringResource(R.string.settings_licences_ui),
                        Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                        color = look.inkMuted,
                        style = Type.sm,
                    )
                }
            }
        }
    }
}

internal fun LazyListScope.homeItems(
    context: Context,
    query: String,
    settings: DeviceSettings,
    controllers: SettingsControllers,
    save: (DeviceChange) -> Unit,
) {
    if (SettingsSearch.showsText(context, SettingsSection.Home, query, description = context.getString(R.string.settings_home_note))) {
        item(key = "home-note") {
            SettingNote(stringResource(R.string.settings_home_note))
        }
    }
    rowItem(SettingsSection.Home, R.string.settings_hide_watched_in_latest, context, query) {
        SwitchSetting(
            SettingsSection.Home,
            R.string.settings_hide_watched_in_latest,
            settings.hideWatchedInLatest,
            { save(DeviceChange.HideWatchedInLatest(on = it)) },
            reset = settings.hideWatchedInLatestReset,
            onReset = { save(DeviceChange.HideWatchedInLatest(on = null)) },
        )
    }
    val libraries = controllers.home.libraries
    if (libraries.isNotEmpty()) {
        for (library in libraries) {
            item(key = "home-library-${library.id}") {
                val label = stringResource(R.string.settings_latest_library, library.name)
                if (SettingsSearch.active(query) &&
                    !SettingsSearch.showsText(context, SettingsSection.Home, query, label = label)
                ) {
                    return@item
                }
                val shown = !settings.homeLatestHidden.contains(library.id)
                SettingSwitchRow(
                    label,
                    shown,
                    { save(DeviceChange.HomeLibraryShown(library.id, it)) },
                    reset = !shown,
                    onReset = { save(DeviceChange.HomeLibraryShown(library.id, null)) },
                )
            }
        }
    }
}
