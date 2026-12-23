package io.github.lgpy.tabbyfin.pages.settings

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.Signed
import io.github.lgpy.tabbyfin.bridge.AccountInfo
import io.github.lgpy.tabbyfin.bridge.DeviceChange
import io.github.lgpy.tabbyfin.bridge.DeviceSettings
import io.github.lgpy.tabbyfin.bridge.IntroSkipperStatus
import io.github.lgpy.tabbyfin.bridge.ServerChange
import io.github.lgpy.tabbyfin.bridge.ServerLanguageSettings
import io.github.lgpy.tabbyfin.bridge.SettingsSkipAction
import io.github.lgpy.tabbyfin.bridge.SettingsSubtitleMode
import io.github.lgpy.tabbyfin.bridge.SubtitleSyncStatus
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Hairline
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.RoundButton
import io.github.lgpy.tabbyfin.ui.Spinner
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look

private const val LAPSE_GUIDE = "https://github.com/Schwponaco-org/lapse-jellyfin-plugin#install"
private const val INTRO_SKIPPER_GUIDE = "https://github.com/intro-skipper/intro-skipper#installation"

@Composable
private fun LoadingRow(text: String) {
    val look = look
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier.fillMaxWidth().padding(vertical = 14.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Spinner(20.dp, look.inkMuted)
            Text(text, color = look.inkMuted, style = Type.sm)
        }
        Hairline()
    }
}

@Composable
private fun ProblemRow(text: String, retry: String, onRetry: () -> Unit) {
    Column(Modifier.fillMaxWidth()) {
        Column(Modifier.fillMaxWidth().padding(vertical = 14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Notice(text, danger = true)
            Button(retry, onRetry, kind = Kind.Quiet, icon = Icons.Refresh)
        }
        Hairline()
    }
}

internal fun LazyListScope.subtitleSyncItems(
    context: Context,
    query: String,
    settings: DeviceSettings,
    controllers: SettingsControllers,
    save: (DeviceChange) -> Unit,
) {
    val state = controllers.subtitleSync
    rowItem(SettingsSection.SubtitleSync, R.string.settings_subtitle_sync, context, query) {
        val look = look
        val status = state.status
        val statusText = when (status) {
            null -> stringResource(R.string.settings_subtitle_sync_checking)
            SubtitleSyncStatus.AVAILABLE -> stringResource(R.string.settings_subtitle_sync_available)
            SubtitleSyncStatus.NO_ACCESS -> stringResource(R.string.settings_subtitle_sync_no_access)
            SubtitleSyncStatus.MISSING -> stringResource(R.string.settings_subtitle_sync_missing)
            SubtitleSyncStatus.FAILED -> stringResource(R.string.settings_subtitle_sync_failed)
        }
        val color = when (status) {
            SubtitleSyncStatus.AVAILABLE -> look.success
            SubtitleSyncStatus.FAILED -> look.danger
            else -> look.inkMuted
        }
        SettingRow(
            stringResource(R.string.settings_subtitle_sync),
            words = stringResource(R.string.settings_subtitle_sync_detail),
            wide = true,
        ) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(statusText, color = color, style = Type.sm)
                RoundButton(
                    Icons.Refresh,
                    stringResource(R.string.settings_subtitle_sync_check_again),
                    { state.generation++ },
                    enabled = !state.checking,
                )
            }
        }
    }
    if (state.status == SubtitleSyncStatus.MISSING) {
        rowItem(SettingsSection.SubtitleSync, R.string.settings_subtitle_sync_guide, context, query) {
            val links = LocalUriHandler.current
            SettingRow(stringResource(R.string.settings_subtitle_sync_guide), wide = true) {
                LinkText(stringResource(R.string.settings_subtitle_sync_guide_open)) {
                    runCatching { links.openUri(LAPSE_GUIDE) }
                }
            }
        }
    }
    rowItem(SettingsSection.SubtitleSync, R.string.settings_subtitle_sync_auto_select, context, query) {
        SwitchSetting(
            SettingsSection.SubtitleSync,
            R.string.settings_subtitle_sync_auto_select,
            settings.subtitleSyncAutoSelect,
            { save(DeviceChange.SubtitleSyncAutoSelect(on = it)) },
            reset = settings.subtitleSyncAutoSelectReset,
            onReset = { save(DeviceChange.SubtitleSyncAutoSelect(on = null)) },
        )
    }
    rowItem(SettingsSection.SubtitleSync, R.string.settings_subtitle_sync_reset_delay, context, query) {
        SwitchSetting(
            SettingsSection.SubtitleSync,
            R.string.settings_subtitle_sync_reset_delay,
            settings.subtitleSyncResetDelay,
            { save(DeviceChange.SubtitleSyncResetDelay(on = it)) },
            reset = settings.subtitleSyncResetDelayReset,
            onReset = { save(DeviceChange.SubtitleSyncResetDelay(on = null)) },
        )
    }
}

internal fun LazyListScope.introSkipperItems(
    context: Context,
    query: String,
    settings: DeviceSettings,
    controllers: SettingsControllers,
    save: (DeviceChange) -> Unit,
) {
    val state = controllers.introSkipper
    rowItem(SettingsSection.IntroSkipper, R.string.settings_intro_skipper, context, query) {
        val look = look
        val links = LocalUriHandler.current
        val status = state.status
        val statusText = when (status) {
            null -> stringResource(R.string.settings_intro_skipper_checking)
            IntroSkipperStatus.AVAILABLE -> stringResource(R.string.settings_intro_skipper_available)
            IntroSkipperStatus.MISSING -> stringResource(R.string.settings_intro_skipper_missing)
            IntroSkipperStatus.NOT_ACTIVE -> stringResource(R.string.settings_intro_skipper_not_active)
            IntroSkipperStatus.ADMIN_REQUIRED -> stringResource(R.string.settings_intro_skipper_admin)
            IntroSkipperStatus.FAILED -> stringResource(R.string.settings_intro_skipper_failed)
        }
        val color = when (status) {
            IntroSkipperStatus.AVAILABLE -> look.success
            IntroSkipperStatus.FAILED -> look.danger
            else -> look.inkMuted
        }
        val address = controllers.account.info?.address
        SettingRow(
            stringResource(R.string.settings_intro_skipper),
            words = stringResource(R.string.settings_intro_skipper_detail),
            wide = true,
        ) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(statusText, color = color, style = Type.sm)
                RoundButton(
                    Icons.Refresh,
                    stringResource(R.string.settings_intro_skipper_refresh),
                    { state.generation++ },
                    enabled = !state.checking,
                )
                RoundButton(
                    Icons.OpenInNew,
                    stringResource(R.string.settings_intro_skipper_open),
                    { address?.let { url -> runCatching { links.openUri(url) } } },
                    enabled = address != null,
                )
            }
        }
    }
    if (state.status == IntroSkipperStatus.MISSING) {
        rowItem(SettingsSection.IntroSkipper, R.string.settings_intro_skipper_guide, context, query) {
            val links = LocalUriHandler.current
            SettingRow(
                stringResource(R.string.settings_intro_skipper_guide),
                words = stringResource(R.string.settings_intro_skipper_guide_description),
                wide = true,
            ) {
                LinkText(stringResource(R.string.settings_intro_skipper_guide_open)) {
                    runCatching { links.openUri(INTRO_SKIPPER_GUIDE) }
                }
            }
        }
    }
    for (skip in settings.skipActions) {
        val label = segmentLabel(skip.kind)
        rowItem(SettingsSection.IntroSkipper, label, context, query) {
            val choices = SettingsSkipAction.entries.map { SettingsChoice(it, skipLabel(context, it)) }
            PickerSetting(
                SettingsSection.IntroSkipper,
                label,
                skipLabel(context, skip.action),
                skip.action,
                choices,
                reset = skip.reset,
                onPick = { save(DeviceChange.SkipAction(kind = skip.kind, action = it)) },
                onReset = { save(DeviceChange.SkipAction(kind = skip.kind, action = null)) },
            )
        }
    }
}

@Composable
private fun AccountRow(info: AccountInfo) {
    val look = look
    val subtitle = "${info.server} · ${info.address}"
    val initial = info.user.firstOrNull()?.uppercase() ?: "?"
    val description = stringResource(R.string.settings_signed_in_as, info.user, subtitle)
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier.fillMaxWidth().padding(vertical = 14.dp).semantics(mergeDescendants = true) {
                contentDescription = description
            },
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                Modifier.size(40.dp).clip(CircleShape).background(look.insetHover),
                contentAlignment = Alignment.Center,
            ) {
                Text(initial, color = look.brand, style = Type.base, fontWeight = FontWeight.SemiBold)
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(info.user, color = look.ink, style = Type.base)
                Text(subtitle, color = look.inkMuted, style = Type.xs, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        Hairline()
    }
}

internal fun LazyListScope.accountItems(
    context: Context,
    query: String,
    controllers: SettingsControllers,
) {
    val info = controllers.account.info
    val accountShown = if (!SettingsSearch.active(query)) {
        true
    } else {
        listOf(R.string.settings_user, R.string.settings_server, R.string.settings_address)
            .mapNotNull { rowSpec(SettingsSection.Account, it) }
            .any { SettingsSearch.shows(context, it, query) }
    }
    if (accountShown) {
        item(key = "account-row") {
            if (info != null) AccountRow(info)
        }
    }
    rowItem(SettingsSection.Account, R.string.settings_server_version, context, query) {
        SettingInfoRow(stringResource(R.string.settings_server_version), info?.serverVersion ?: "?")
    }
}

@Composable
private fun ServerLanguageRow(
    signed: Signed,
    state: ServerLanguageState,
    label: Int,
    value: String,
    current: String,
    choices: List<io.github.lgpy.tabbyfin.bridge.ServerLanguageChoice>,
    onPick: (String) -> ServerChange,
) {
    PickerSetting(
        SettingsSection.Languages,
        label,
        value,
        current,
        choices.map { SettingsChoice(it.code, it.label) },
        onPick = {
            val change = onPick(it)
            state.applyChange(change)
            signed.live.changeServer(change)
        },
    )
}

internal fun LazyListScope.languageItems(
    context: Context,
    query: String,
    signed: Signed,
    controllers: SettingsControllers,
) {
    val state = controllers.serverLanguages
    val data = state.data
    if (data == null) {
        if (state.failed) {
            item(key = "languages-failed") {
                ProblemRow(
                    stringResource(R.string.settings_load_failed),
                    stringResource(R.string.settings_retry),
                ) {
                    state.failed = false
                    state.data = null
                    state.reload++
                }
            }
        } else {
            item(key = "languages-loading") {
                LoadingRow(stringResource(R.string.settings_loading))
            }
        }
        return
    }
    if (SettingsSearch.showsText(
            context,
            SettingsSection.Languages,
            query,
            description = context.getString(R.string.settings_languages_note),
        )
    ) {
        item(key = "languages-note") { SettingNote(stringResource(R.string.settings_languages_note)) }
    }
    rowItem(SettingsSection.Languages, R.string.settings_audio_language, context, query) {
        val value = data.audioChoices.firstOrNull { it.code == data.audioLanguage }?.label ?: data.audioLanguage
        ServerLanguageRow(
            signed,
            state,
            R.string.settings_audio_language,
            value,
            data.audioLanguage,
            data.audioChoices,
        ) { ServerChange.AudioLanguage(it) }
    }
    rowItem(SettingsSection.Languages, R.string.settings_play_default_audio, context, query) {
        val labelText = stringResource(R.string.settings_play_default_audio)
        val words = stringResource(R.string.settings_play_default_audio_description)
        SettingSwitchRow(
            labelText,
            data.playDefaultAudio,
            { on ->
                val change = ServerChange.PlayDefaultAudio(on)
                state.applyChange(change)
                signed.live.changeServer(change)
            },
            words = words,
        )
    }
    rowItem(SettingsSection.Languages, R.string.settings_remember_audio, context, query) {
        SettingSwitchRow(
            stringResource(R.string.settings_remember_audio),
            data.rememberAudio,
            { on ->
                val change = ServerChange.RememberAudio(on)
                state.applyChange(change)
                signed.live.changeServer(change)
            },
            words = stringResource(R.string.settings_remember_audio_description),
        )
    }
    rowItem(SettingsSection.Languages, R.string.settings_subtitle_language, context, query) {
        val value = data.subtitleChoices.firstOrNull { it.code == data.subtitleLanguage }?.label ?: data.subtitleLanguage
        ServerLanguageRow(
            signed,
            state,
            R.string.settings_subtitle_language,
            value,
            data.subtitleLanguage,
            data.subtitleChoices,
        ) { ServerChange.SubtitleLanguage(it) }
    }
    rowItem(SettingsSection.Languages, R.string.settings_subtitle_mode, context, query) {
        val choices = SettingsSubtitleMode.entries.map { SettingsChoice(it, modeLabel(context, it)) }
        PickerSetting(
            SettingsSection.Languages,
            R.string.settings_subtitle_mode,
            modeLabel(context, data.subtitleMode),
            data.subtitleMode,
            choices,
            onPick = {
                val change = ServerChange.SubtitleMode(it)
                state.applyChange(change)
                signed.live.changeServer(change)
            },
        )
    }
    rowItem(SettingsSection.Languages, R.string.settings_remember_subtitles, context, query) {
        SettingSwitchRow(
            stringResource(R.string.settings_remember_subtitles),
            data.rememberSubtitles,
            { on ->
                val change = ServerChange.RememberSubtitles(on)
                state.applyChange(change)
                signed.live.changeServer(change)
            },
            words = stringResource(R.string.settings_remember_subtitles_description),
        )
    }
}
