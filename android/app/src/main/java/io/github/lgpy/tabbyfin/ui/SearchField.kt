package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * The search page's field: 48 tall in a pill, the search icon at its left end and a clear button
 * at its right while it has text. It takes the keyboard when [focusRequester] asks.
 */
@Composable
fun SearchField(
    value: String,
    onChange: (String) -> Unit,
    label: String,
    hint: String,
    clearLabel: String,
    modifier: Modifier = Modifier,
    focusRequester: FocusRequester? = null,
    enabled: Boolean = true,
    onSearch: () -> Unit = {},
) {
    val look = look
    val touches = remember { MutableInteractionSource() }
    val focused by touches.collectIsFocusedAsState()
    BasicTextField(
        value = value,
        onValueChange = onChange,
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
            .remoteField(value.isEmpty())
            .semantics { contentDescription = label },
        enabled = enabled,
        singleLine = true,
        textStyle = Type.base.copy(color = look.ink),
        cursorBrush = SolidColor(look.brand),
        keyboardOptions = KeyboardOptions(
            autoCorrectEnabled = false,
            keyboardType = KeyboardType.Text,
            imeAction = ImeAction.Search,
            showKeyboardOnFocus = !tv,
        ),
        keyboardActions = KeyboardActions(onSearch = { onSearch() }),
        interactionSource = touches,
    ) { inner ->
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 48.dp)
                .clip(CircleShape)
                .background(look.inset)
                .border(if (focused) 2.dp else 1.dp, if (focused) look.brand else look.surfaceBorder, CircleShape)
                .padding(start = 16.dp, end = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Search, null, Modifier.size(22.dp), tint = look.inkMuted)
            Box(Modifier.weight(1f)) {
                if (value.isEmpty()) {
                    Text(hint, color = look.inkMuted, style = Type.base, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                inner()
            }
            if (value.isNotEmpty()) {
                RoundButton(Icons.Close, clearLabel, { onChange("") }, frosted = false)
            }
        }
    }
}
