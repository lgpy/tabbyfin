package io.github.lgpy.tabbyfin.pages

import androidx.compose.runtime.Composable

/** A menu of the player's. */
enum class PlayerMenu { More, Audio, Subtitles, Quality, Speed, Chapters, Queue, Sleep, Info }

/** Shows [menu] over the player. A menu may lead to another by itself. */
@Composable
fun PlayerMenus(menu: PlayerMenu, onClose: () -> Unit) = Unit
