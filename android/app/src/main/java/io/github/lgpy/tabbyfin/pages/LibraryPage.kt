package io.github.lgpy.tabbyfin.pages

import androidx.compose.runtime.Composable
import io.github.lgpy.tabbyfin.bridge.LibraryInfo
import io.github.lgpy.tabbyfin.ui.Empty

/** A library: its grid, sort, filters and jumps. */
@Composable
fun LibraryPage(library: LibraryInfo) = Empty(library.name)

/** A folder inside a library. */
@Composable
fun FolderPage(id: String, name: String) = Empty(name)
