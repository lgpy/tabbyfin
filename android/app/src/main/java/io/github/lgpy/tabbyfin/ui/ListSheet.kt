package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** A sheet whose rows are a lazy list, for pickers whose choices can be long. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ListSheet(title: String?, onClose: () -> Unit, rows: LazyListScope.() -> Unit) {
    val look = look
    if (tv) return SideList(title, onClose, rows)
    ModalBottomSheet(
        onDismissRequest = onClose,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        sheetMaxWidth = 560.dp,
        shape = Shapes.sheet,
        containerColor = look.surface,
        contentColor = look.ink,
        scrimColor = look.scrim,
        dragHandle = {
            Box(
                Modifier
                    .padding(top = 10.dp, bottom = 6.dp)
                    .size(32.dp, 4.dp)
                    .clip(CircleShape)
                    .background(look.inkMuted.copy(alpha = 0.5f)),
            )
        },
    ) {
        // The sheet is a window of its own, which has the look again.
        Themed(look) {
            Column(Modifier.fillMaxWidth()) {
                if (title != null) {
                    Text(
                        title,
                        Modifier.padding(horizontal = 24.dp, vertical = 8.dp).semantics { heading() },
                        style = Type.lg,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                LazyColumn(
                    Modifier.fillMaxWidth().heightIn(max = 560.dp),
                    contentPadding = PaddingValues(start = 8.dp, end = 8.dp, bottom = 12.dp),
                    content = rows,
                )
            }
        }
    }
}
