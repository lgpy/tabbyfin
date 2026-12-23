package io.github.lgpy.tabbyfin.pages

import androidx.compose.runtime.Composable
import io.github.lgpy.tabbyfin.bridge.LibraryInfo
import io.github.lgpy.tabbyfin.pages.library.LibraryScreen

/** A library: its grid, sort, filters and jumps. */
@Composable
fun LibraryPage(library: LibraryInfo) = LibraryScreen(library.id, library.name)

/** A folder inside a library. */
@Composable
fun FolderPage(id: String, name: String) = LibraryScreen(id, name)
