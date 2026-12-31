package io.github.lgpy.tabbyfin.pages.library

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.LibraryChange
import io.github.lgpy.tabbyfin.bridge.LibraryFilters
import io.github.lgpy.tabbyfin.bridge.LibraryMark
import io.github.lgpy.tabbyfin.bridge.LibrarySetup
import io.github.lgpy.tabbyfin.bridge.LibraryValueKind
import io.github.lgpy.tabbyfin.bridge.LibraryViewState
import io.github.lgpy.tabbyfin.ui.Field
import io.github.lgpy.tabbyfin.ui.Hairline
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.ListRow
import io.github.lgpy.tabbyfin.ui.PillMark
import io.github.lgpy.tabbyfin.ui.Sheet
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.ValuePill
import io.github.lgpy.tabbyfin.ui.look

/** The filter rows the library's Filters sheet offers. */
internal enum class FilterRow { Progress, Rating, Values, Year, Resolution }

/** A sheet open over the library grid. */
internal sealed interface LibrarySheet {
    data object Sort : LibrarySheet
    data object Filters : LibrarySheet
    data class Choices(val row: FilterRow) : LibrarySheet
    data object Values : LibrarySheet
}

internal fun LibraryMark.pillMark(): PillMark = when (this) {
    LibraryMark.OFF -> PillMark.Off
    LibraryMark.INCLUDED -> PillMark.Included
    LibraryMark.EXCLUDED -> PillMark.Excluded
}

@Composable
internal fun LibrarySortSheet(
    setup: LibrarySetup,
    view: LibraryViewState,
    onChange: (LibraryChange) -> Unit,
    onClose: () -> Unit,
) {
    Sheet(stringResource(R.string.library_filter_sort), onClose) {
        for (choice in setup.sorts) {
            val chosen = choice.key == view.sort
            SortRow(choice.key, choice.label, chosen, view.descending) {
                onChange(if (chosen) LibraryChange.Order else LibraryChange.Sort(choice.key))
            }
        }
    }
}

/**
 * A sort to choose. The chosen one has its order's arrow, and pressed again turns it round (or
 * shuffles again), so the sheet stays open.
 */
@Composable
internal fun SortRow(key: String, label: String, chosen: Boolean, descending: Boolean, onClick: () -> Unit) {
    val random = key == "random"
    ListRow(
        label,
        onClick,
        icon = when (key) {
            "added" -> Icons.LibraryAdd
            "released" -> Icons.CalendarMonth
            "rating" -> Icons.Star
            "runtime" -> Icons.Schedule
            "random" -> Icons.Shuffle
            else -> Icons.SortByAlpha
        },
        chosen = chosen,
        mark = if (random) Icons.Refresh else if (descending) Icons.ArrowDownward else Icons.ArrowUpward,
        markLabel = stringResource(
            if (random) R.string.library_shuffle_again
            else if (descending) R.string.library_sort_descending
            else R.string.library_sort_ascending,
        ),
    )
}

@Composable
internal fun LibraryFiltersSheet(
    setup: LibrarySetup,
    filters: LibraryFilters,
    view: LibraryViewState,
    onChange: (LibraryChange) -> Unit,
    onOpen: (FilterRow) -> Unit,
    onClose: () -> Unit,
) {
    val progressText = stringResource(R.string.library_filter_progress)
    val ratingText = stringResource(R.string.library_filter_rating)
    val valuesText = stringResource(R.string.library_filter_values)
    val yearText = stringResource(R.string.library_filter_year)
    val resolutionText = stringResource(R.string.library_filter_resolution)
    val anyRating = stringResource(R.string.library_any_rating)
    val anyYear = stringResource(R.string.library_any_year)
    val clearText = stringResource(R.string.library_filter_clear)
    Sheet(stringResource(R.string.library_filters), onClose) {
        ListRow(
            progressText,
            { onOpen(FilterRow.Progress) },
            icon = Icons.Visibility,
            value = progressLabel(setup, view.progress),
        )
        if (filters.ratings.isNotEmpty()) {
            ListRow(
                ratingText,
                { onOpen(FilterRow.Rating) },
                icon = Icons.Person,
                value = view.rating ?: anyRating,
            )
        }
        if (filters.genres.isNotEmpty() || filters.tags.isNotEmpty()) {
            ListRow(
                valuesText,
                { onOpen(FilterRow.Values) },
                icon = Icons.Layers,
                // With none picked it's the row's own name.
                value = view.valuesSummary.takeIf { it != valuesText },
            )
        }
        if (filters.years.isNotEmpty()) {
            ListRow(
                yearText,
                { onOpen(FilterRow.Year) },
                icon = Icons.WatchLater,
                value = view.year ?: anyYear,
            )
        }
        if (filters.resolution) {
            ListRow(
                resolutionText,
                { onOpen(FilterRow.Resolution) },
                icon = Icons.HighQuality,
                value = resolutionLabel(setup, view.resolution),
            )
        }
        Hairline(Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
        ListRow(
            clearText,
            {
                if (view.filtered) {
                    onChange(LibraryChange.Clear)
                    onClose()
                }
            },
            icon = Icons.Close,
            enabled = view.filtered,
        )
    }
}

@Composable
internal fun LibraryChoicesSheet(
    row: FilterRow,
    setup: LibrarySetup,
    filters: LibraryFilters,
    view: LibraryViewState,
    onChange: (LibraryChange) -> Unit,
    onClose: () -> Unit,
) {
    val titleRes = when (row) {
        FilterRow.Progress -> R.string.library_filter_progress
        FilterRow.Rating -> R.string.library_filter_rating
        FilterRow.Year -> R.string.library_filter_year
        FilterRow.Resolution -> R.string.library_filter_resolution
        FilterRow.Values -> R.string.library_filter_values
    }
    Sheet(stringResource(titleRes), onClose) {
        when (row) {
            FilterRow.Progress -> for (choice in setup.progress) {
                ListRow(
                    choice.label,
                    {
                        onChange(LibraryChange.Progress(choice.key))
                        onClose()
                    },
                    chosen = choice.key == view.progress,
                )
            }
            FilterRow.Rating -> {
                ListRow(
                    stringResource(R.string.library_any_rating),
                    {
                        onChange(LibraryChange.Rating(null))
                        onClose()
                    },
                    chosen = view.rating == null,
                )
                for (rating in filters.ratings) {
                    ListRow(
                        rating,
                        {
                            onChange(LibraryChange.Rating(rating))
                            onClose()
                        },
                        chosen = view.rating == rating,
                    )
                }
            }
            FilterRow.Year -> {
                ListRow(
                    stringResource(R.string.library_any_year),
                    {
                        onChange(LibraryChange.Year(null))
                        onClose()
                    },
                    chosen = view.year == null,
                )
                for (year in filters.years) {
                    ListRow(
                        year,
                        {
                            onChange(LibraryChange.Year(year))
                            onClose()
                        },
                        chosen = view.year == year,
                    )
                }
            }
            FilterRow.Resolution -> {
                val current = view.resolution ?: setup.resolutions.firstOrNull()?.key
                for (choice in setup.resolutions) {
                    ListRow(
                        choice.label,
                        {
                            onChange(LibraryChange.Resolution(choice.key))
                            onClose()
                        },
                        chosen = choice.key == current,
                    )
                }
            }
            FilterRow.Values -> Unit
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun LibraryValueFiltersSheet(
    id: String,
    filters: LibraryFilters,
    view: LibraryViewState,
    onChange: (LibraryChange) -> Unit,
    onClose: () -> Unit,
) {
    val signed = LocalSigned.current
    val look = look
    var search by remember { mutableStateOf("") }
    val shown = remember(id, filters, search, view) {
        signed.live.libraryMatchValues(id, filters, search)
    }
    Sheet(stringResource(R.string.library_filter_values), onClose) {
        Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            val find = stringResource(R.string.library_values_find)
            Field(
                search,
                { search = it },
                find,
                showLabel = false,
                hint = find,
                icon = Icons.Search,
                clears = true,
            )
            if (view.valuesChosen.isNotEmpty()) {
                FlowRow(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    for (chosen in view.valuesChosen) {
                        ValuePill(
                            text = chosen.value,
                            mark = chosen.mark.pillMark(),
                            onClick = { onChange(LibraryChange.Value(chosen.kind, chosen.value, false)) },
                            onLongClick = { onChange(LibraryChange.Value(chosen.kind, chosen.value, true)) },
                        )
                    }
                }
            }
            if (shown.isEmpty()) {
                Text(
                    stringResource(R.string.library_values_none_match, search.trim()),
                    color = look.inkMuted,
                    style = Type.sm,
                )
            } else {
                val genresTitle = stringResource(R.string.library_values_genres)
                val tagsTitle = stringResource(R.string.library_values_tags)
                val groups = listOf(
                    LibraryValueKind.GENRE to genresTitle,
                    LibraryValueKind.TAG to tagsTitle,
                )
                var first = true
                for ((kind, title) in groups) {
                    val group = shown.filter { it.kind == kind }
                    if (group.isEmpty()) continue
                    if (!first) Spacer(Modifier.height(2.dp))
                    first = false
                    Text(
                        title.uppercase(),
                        Modifier.semantics { heading() },
                        color = look.inkMuted,
                        style = Type.xs,
                        fontWeight = FontWeight.SemiBold,
                    )
                    FlowRow(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        for (value in group) {
                            ValuePill(
                                text = value.value,
                                mark = value.mark.pillMark(),
                                onClick = { onChange(LibraryChange.Value(value.kind, value.value, false)) },
                                onLongClick = { onChange(LibraryChange.Value(value.kind, value.value, true)) },
                            )
                        }
                    }
                }
            }
            Text(
                stringResource(R.string.library_values_hint_touch),
                color = look.inkMuted,
                style = Type.xs,
            )
        }
    }
}
