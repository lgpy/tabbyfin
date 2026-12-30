package io.github.lgpy.tabbyfin.pages.library

import androidx.compose.ui.text.style.TextAlign
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.LibrarySetup
import io.github.lgpy.tabbyfin.bridge.LibraryViewState
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.SelectPill
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.look

/** A library's name with its count on the same baseline, then sort and Filters. With no [title] the count is between those. */
@Composable
internal fun LibraryToolbar(
    title: String?,
    total: Int?,
    view: LibraryViewState,
    setup: LibrarySetup,
    onSort: () -> Unit,
    onFilters: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val look = look
    Column(modifier) {
        if (title != null) Row(Modifier.fillMaxWidth().padding(bottom = 16.dp)) {
            Text(
                title,
                Modifier.weight(1f, fill = false).alignByBaseline(),
                style = Type.title,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (total != null) {
                Spacer(Modifier.width(12.dp))
                Text(
                    pluralStringResource(R.plurals.library_item_count, total, total),
                    Modifier.alignByBaseline(),
                    color = look.inkMuted,
                    style = Type.sm,
                )
            }
        }
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            val maxSort = (maxWidth - 104.dp - 16.dp - if (title == null) 64.dp else 0.dp).coerceAtLeast(126.dp)
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                SelectPill(
                    text = stringResource(R.string.library_sort_pill, sortLabel(setup, view.sort)),
                    onClick = onSort,
                    trailing = Icons.ArrowDropDown,
                    modifier = Modifier.widthIn(min = 126.dp, max = maxSort),
                )
                Text(
                    if (title == null && total != null) pluralStringResource(R.plurals.library_item_count, total, total) else "",
                    Modifier.weight(1f),
                    color = look.inkMuted,
                    style = Type.sm,
                    textAlign = TextAlign.Center,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                SelectPill(
                    text = stringResource(R.string.library_filters),
                    onClick = onFilters,
                    on = view.filtered,
                    trailing = Icons.ArrowDropDown,
                    modifier = Modifier.widthIn(min = 104.dp),
                )
            }
        }
        Spacer(Modifier.height(12.dp))
    }
}

internal fun sortLabel(setup: LibrarySetup, key: String): String =
    setup.sorts.firstOrNull { it.key == key }?.label ?: key

internal fun progressLabel(setup: LibrarySetup, key: String): String =
    setup.progress.firstOrNull { it.key == key }?.label ?: key

internal fun resolutionLabel(setup: LibrarySetup, key: String?): String {
    val wanted = key ?: setup.resolutions.firstOrNull()?.key
    return setup.resolutions.firstOrNull { it.key == wanted }?.label ?: wanted.orEmpty()
}
