package io.github.lgpy.tabbyfin.pages

import androidx.compose.runtime.Composable
import io.github.lgpy.tabbyfin.ui.Empty

/** The settings' list, or one [section] of them. */
@Composable
fun SettingsPage(section: String?) = Empty(section.orEmpty())
