package io.github.lgpy.tabbyfin.pages.settings

import android.content.Context
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.vector.ImageVector
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.ui.Icons

/** Where a section's settings are kept, which is how the list groups them. */
enum class SettingsStore(val title: Int, val icon: ImageVector) {
    Device(R.string.settings_store_device, Icons.Smartphone),
    Integrations(R.string.settings_store_integrations, Icons.Sync),
    Server(R.string.settings_store_server, Icons.Dns),
}

/** The settings' sections, in the list's order. */
enum class SettingsSection(
    val key: String,
    val store: SettingsStore,
    val title: Int,
    val icon: ImageVector,
) {
    Appearance("appearance", SettingsStore.Device, R.string.settings_section_appearance, Icons.Palette),
    Home("home", SettingsStore.Device, R.string.settings_section_home, Icons.Home),
    Playback("playback", SettingsStore.Device, R.string.settings_section_playback, Icons.PlayCircle),
    TrackLanguages("track-languages", SettingsStore.Device, R.string.settings_section_track_languages, Icons.Translate),
    Subtitles("subtitles", SettingsStore.Device, R.string.settings_section_subtitles, Icons.Subtitles),
    Downloads("downloads", SettingsStore.Device, R.string.settings_section_downloads, Icons.Download),
    Storage("storage", SettingsStore.Device, R.string.settings_section_storage, Icons.Storage),
    Picks("picks", SettingsStore.Device, R.string.settings_section_picks, Icons.History),
    About("about", SettingsStore.Device, R.string.settings_section_about, Icons.Info),
    SubtitleSync("subtitle-sync", SettingsStore.Integrations, R.string.settings_section_subtitle_sync, Icons.Sync),
    IntroSkipper("intro-skipper", SettingsStore.Integrations, R.string.settings_section_intro_skipper, Icons.SkipNext),
    Account("account", SettingsStore.Server, R.string.settings_section_account, Icons.AccountCircle),
    Languages("languages", SettingsStore.Server, R.string.settings_section_languages, Icons.Translate);

    val isFirstOfStore: Boolean get() = SettingsSection.entries.first { it.store == store } == this

    companion object {
        fun fromKey(key: String?): SettingsSection? = entries.firstOrNull { it.key == key }
    }
}

/** One setting row as the search sees it: its label, description, detail and config key. */
@Immutable
data class SettingsRowSpec(
    val section: SettingsSection,
    val label: Int? = null,
    val description: Int? = null,
    val detail: Int? = null,
    val key: String = "",
)

/** What a row says under its name on a touch screen: the description, else the detail. */
val SettingsRowSpec.words: Int?
    get() = description ?: detail

/** Every row of every section, for the search. Rows a section builds from its server data
 * aren't here; the search finds that section through its own rows, as the desktop does. */
fun settingsRowSpecs(): List<SettingsRowSpec> = listOf(
    SettingsRowSpec(SettingsSection.Appearance, R.string.settings_theme, key = "theme"),
    SettingsRowSpec(SettingsSection.Appearance, R.string.settings_text_size, detail = R.string.settings_text_size_detail, key = "text_size"),
    SettingsRowSpec(SettingsSection.Appearance, R.string.settings_animations, key = "animations"),
    SettingsRowSpec(SettingsSection.Appearance, R.string.settings_spoilers, R.string.settings_spoilers_description, R.string.settings_spoilers_detail, "hide_spoilers"),
    SettingsRowSpec(SettingsSection.Appearance, R.string.settings_language, detail = R.string.settings_language_detail, key = "language"),

    SettingsRowSpec(SettingsSection.Home, description = R.string.settings_home_note),
    SettingsRowSpec(SettingsSection.Home, R.string.settings_hide_watched_in_latest, key = "home.hide_watched_in_latest"),

    SettingsRowSpec(SettingsSection.Playback, R.string.settings_autoplay, key = "autoplay_next_episode"),
    SettingsRowSpec(SettingsSection.Playback, R.string.settings_seek_step, R.string.settings_seek_step_touch, R.string.settings_seek_step_detail, "seek_step"),
    SettingsRowSpec(SettingsSection.Playback, R.string.settings_default_speed, detail = R.string.settings_default_speed_detail, key = "default_speed"),
    SettingsRowSpec(SettingsSection.Playback, R.string.settings_bitrate, R.string.settings_bitrate_description, R.string.settings_bitrate_detail, "max_streaming_bitrate"),
    SettingsRowSpec(SettingsSection.Playback, R.string.settings_cast_bitrate, R.string.settings_cast_bitrate_description, R.string.settings_cast_bitrate_detail, "cast_max_bitrate"),
    SettingsRowSpec(SettingsSection.Playback, R.string.settings_hevc, detail = R.string.settings_hevc_detail, key = "prefer_hevc"),
    SettingsRowSpec(SettingsSection.Playback, R.string.settings_av1, detail = R.string.settings_av1_detail, key = "prefer_av1"),
    SettingsRowSpec(SettingsSection.Playback, R.string.settings_player, detail = R.string.settings_player_detail, key = "android_player"),

    SettingsRowSpec(SettingsSection.TrackLanguages, R.string.settings_known_languages, R.string.settings_known_languages_description, key = "track_languages.known"),
    SettingsRowSpec(SettingsSection.TrackLanguages, description = R.string.settings_track_languages_note),
    SettingsRowSpec(SettingsSection.TrackLanguages, R.string.settings_movie_tracks, R.string.settings_movie_tracks_description, key = "track_languages.movie.audio, track_languages.movie.subtitles"),
    SettingsRowSpec(SettingsSection.TrackLanguages, R.string.settings_series_tracks, R.string.settings_series_tracks_description, key = "track_languages.series.audio, track_languages.series.subtitles"),
    SettingsRowSpec(SettingsSection.TrackLanguages, R.string.settings_anime_tracks, R.string.settings_anime_tracks_description, key = "track_languages.anime.audio, track_languages.anime.subtitles"),

    SettingsRowSpec(SettingsSection.Subtitles, description = R.string.settings_subtitles_note),
    SettingsRowSpec(SettingsSection.Subtitles, R.string.settings_subtitle_color, detail = R.string.settings_subtitle_color_detail, key = "subtitle_color"),
    SettingsRowSpec(SettingsSection.Subtitles, R.string.settings_subtitle_style, detail = R.string.settings_subtitle_style_detail, key = "subtitle_style"),
    SettingsRowSpec(SettingsSection.Subtitles, R.string.settings_subtitle_size, R.string.settings_subtitle_size_description, R.string.settings_subtitle_size_detail, "subtitle_scale"),
    SettingsRowSpec(SettingsSection.Subtitles, R.string.settings_subtitle_position, detail = R.string.settings_subtitle_position_detail, key = "subtitle_position"),

    SettingsRowSpec(SettingsSection.Downloads, R.string.settings_wifi_only, detail = R.string.settings_wifi_only_detail, key = "download_wifi_only"),
    SettingsRowSpec(SettingsSection.Downloads, R.string.settings_downloads_folder, R.string.settings_downloads_folder_description, R.string.settings_downloads_folder_detail),

    SettingsRowSpec(SettingsSection.Storage, R.string.settings_image_cache, R.string.settings_image_cache_description, R.string.settings_image_cache_detail),
    SettingsRowSpec(SettingsSection.Storage, R.string.settings_logs, R.string.settings_logs_detail),

    SettingsRowSpec(SettingsSection.Picks, R.string.settings_watched, detail = R.string.settings_watched_detail),
    SettingsRowSpec(SettingsSection.Picks, R.string.settings_simkl, detail = R.string.settings_simkl_detail),

    SettingsRowSpec(SettingsSection.About, R.string.settings_version),
    SettingsRowSpec(SettingsSection.About, R.string.settings_check_for_updates, R.string.settings_check_for_updates_description, R.string.settings_check_for_updates_detail, "check_for_updates"),
    SettingsRowSpec(SettingsSection.About, R.string.settings_licences, R.string.settings_licences_description),

    SettingsRowSpec(SettingsSection.SubtitleSync, R.string.settings_subtitle_sync, detail = R.string.settings_subtitle_sync_detail),
    SettingsRowSpec(SettingsSection.SubtitleSync, R.string.settings_subtitle_sync_guide),
    SettingsRowSpec(SettingsSection.SubtitleSync, R.string.settings_subtitle_sync_auto_select, R.string.settings_subtitle_sync_auto_select_description, R.string.settings_subtitle_sync_auto_select_detail, "subtitle_sync_auto_select"),
    SettingsRowSpec(SettingsSection.SubtitleSync, R.string.settings_subtitle_sync_reset_delay, detail = R.string.settings_subtitle_sync_reset_delay_detail, key = "subtitle_sync_reset_delay"),

    SettingsRowSpec(SettingsSection.IntroSkipper, R.string.settings_intro_skipper, detail = R.string.settings_intro_skipper_touch),
    SettingsRowSpec(SettingsSection.IntroSkipper, R.string.settings_intro_skipper_guide, R.string.settings_intro_skipper_guide_description),
    SettingsRowSpec(SettingsSection.IntroSkipper, R.string.settings_skip_intro, key = "skip_actions.intro"),
    SettingsRowSpec(SettingsSection.IntroSkipper, R.string.settings_skip_recap, key = "skip_actions.recap"),
    SettingsRowSpec(SettingsSection.IntroSkipper, R.string.settings_skip_preview, key = "skip_actions.preview"),
    SettingsRowSpec(SettingsSection.IntroSkipper, R.string.settings_skip_commercial, key = "skip_actions.commercial"),
    SettingsRowSpec(SettingsSection.IntroSkipper, R.string.settings_skip_credits, detail = R.string.settings_skip_credits_touch, key = "skip_actions.outro"),

    SettingsRowSpec(SettingsSection.Account, R.string.settings_user),
    SettingsRowSpec(SettingsSection.Account, R.string.settings_server),
    SettingsRowSpec(SettingsSection.Account, R.string.settings_address),
    SettingsRowSpec(SettingsSection.Account, R.string.settings_server_version),

    SettingsRowSpec(SettingsSection.Languages, description = R.string.settings_languages_note),
    SettingsRowSpec(SettingsSection.Languages, R.string.settings_audio_language, key = "AudioLanguagePreference"),
    SettingsRowSpec(SettingsSection.Languages, R.string.settings_play_default_audio, R.string.settings_play_default_audio_description, key = "PlayDefaultAudioTrack"),
    SettingsRowSpec(SettingsSection.Languages, R.string.settings_remember_audio, R.string.settings_remember_audio_description, key = "RememberAudioSelections"),
    SettingsRowSpec(SettingsSection.Languages, R.string.settings_subtitle_language, R.string.settings_subtitle_language_description, key = "SubtitleLanguagePreference"),
    SettingsRowSpec(SettingsSection.Languages, R.string.settings_subtitle_mode, R.string.settings_subtitle_mode_description, R.string.settings_subtitle_mode_detail, "SubtitleMode"),
    SettingsRowSpec(SettingsSection.Languages, R.string.settings_remember_subtitles, R.string.settings_remember_subtitles_description, key = "RememberSubtitleSelections"),
)

private val specsBySection: Map<SettingsSection, Map<Int?, SettingsRowSpec>> by lazy {
    settingsRowSpecs().groupBy { it.section }.mapValues { (_, specs) -> specs.associateBy { it.label } }
}

/** The searchable spec of a drawn row, by its section and label resource. */
fun rowSpec(section: SettingsSection, label: Int): SettingsRowSpec? = specsBySection[section]?.get(label)

/** The search: every word typed has to be somewhere in the store's or section's name, the row's
 * label, description, detail or config key, ignoring case. */
object SettingsSearch {
    fun active(query: String): Boolean = query.trim().isNotEmpty()

    private fun contains(context: Context, section: SettingsSection, query: String, texts: List<String>): Boolean {
        val words = query.trim().lowercase().split(Regex("\\s+")).filter { it.isNotEmpty() }
        if (words.isEmpty()) return true
        val haystack = buildList {
            add(context.getString(section.store.title))
            add(context.getString(section.title))
            addAll(texts)
        }.joinToString(" ").lowercase()
        return words.all { haystack.contains(it) }
    }

    fun shows(context: Context, spec: SettingsRowSpec, query: String): Boolean {
        val texts = listOfNotNull(
            spec.label?.let { context.getString(it) },
            spec.description?.let { context.getString(it) },
            spec.detail?.let { context.getString(it) },
            spec.key.takeIf { it.isNotEmpty() },
        )
        return contains(context, spec.section, query, texts)
    }

    fun showsText(
        context: Context,
        section: SettingsSection,
        query: String,
        label: String? = null,
        description: String? = null,
        detail: String? = null,
        key: String = "",
    ): Boolean = contains(
        context,
        section,
        query,
        listOfNotNull(label, description, detail, key.takeIf { it.isNotEmpty() }),
    )

    fun sectionMatches(context: Context, section: SettingsSection, specs: List<SettingsRowSpec>, query: String): Boolean =
        specs.any { it.section == section && shows(context, it, query) }
}

/** The sections the search finds, in the list's order. */
fun searchSections(context: Context, query: String, specs: List<SettingsRowSpec>): List<SettingsSection> =
    SettingsSection.entries.filter { SettingsSearch.sectionMatches(context, it, specs, query) }
