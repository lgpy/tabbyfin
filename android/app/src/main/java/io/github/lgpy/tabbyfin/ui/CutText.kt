package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R

private val BREAKS = Regex("\\s*\\n\\s*")

/** Words for a few lines, their paragraphs run together: a blank line would be one of the few. */
fun String.inOneParagraph(): String = replace(BREAKS, " ").trim()

/** Long words cut to [rows] lines, with *More* under them. A press on either opens the rest. */
@Composable
fun CutText(text: String, rows: Int, open: Boolean, onToggle: () -> Unit, modifier: Modifier = Modifier) {
    var cut by remember(text) { mutableStateOf(false) }
    val shown = remember(text, open) { if (open) text else text.inOneParagraph() }
    val name = stringResource(if (open) R.string.item_show_less else R.string.item_show_more)
    val press = if (open || cut) {
        Modifier
            .focusRing(Shapes.card)
            .clickable(interactionSource = null, indication = null, onClickLabel = name, role = Role.Button, onClick = onToggle)
    } else {
        Modifier
    }
    Column(modifier.then(press)) {
        Text(
            shown,
            color = look.ink,
            style = Type.base,
            maxLines = if (open) Int.MAX_VALUE else rows,
            overflow = TextOverflow.Ellipsis,
            onTextLayout = { if (!open) cut = it.hasVisualOverflow },
        )
        if (open || cut) {
            Text(
                stringResource(if (open) R.string.item_less else R.string.item_more),
                Modifier.padding(vertical = 6.dp),
                color = look.brand,
                style = Type.sm,
                fontWeight = FontWeight.SemiBold,
            )
        }
    }
}
