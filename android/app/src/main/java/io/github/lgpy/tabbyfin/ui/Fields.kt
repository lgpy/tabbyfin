package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R

/** A line of text to fill in. [label] is written over it, or with [hint] alone only read out. */
@Composable
fun Field(
    value: String,
    onChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    hint: String = "",
    showLabel: Boolean = true,
    icon: ImageVector? = null,
    password: Boolean = false,
    /** What a password manager fills in here. */
    fills: ContentType? = null,
    enabled: Boolean = true,
    /** A cross at its end empties it. */
    clears: Boolean = false,
    keyboard: KeyboardType = if (password) KeyboardType.Password else KeyboardType.Text,
    action: ImeAction = ImeAction.Next,
    onAction: (() -> Unit)? = null,
    focusRequester: FocusRequester? = null,
) {
    val look = look
    val touches = remember { MutableInteractionSource() }
    val focused by touches.collectIsFocusedAsState()
    var seen by remember { mutableStateOf(false) }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (showLabel) Text(label, color = look.inkMuted, style = Type.sm)
        BasicTextField(
            value,
            onChange,
            Modifier
                .fillMaxWidth()
                .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
                .remoteField(value.isEmpty())
                .semantics {
                    contentDescription = label
                    if (fills != null) contentType = fills
                },
            enabled = enabled,
            singleLine = true,
            textStyle = Type.base.copy(color = look.ink),
            cursorBrush = SolidColor(look.brand),
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = keyboard, imeAction = action, showKeyboardOnFocus = !tv),
            keyboardActions = if (onAction != null) KeyboardActions { onAction() } else KeyboardActions.Default,
            visualTransformation = if (password && !seen) PasswordVisualTransformation() else VisualTransformation.None,
            interactionSource = touches,
        ) { field ->
            Row(
                Modifier
                    .clip(Shapes.control)
                    .background(look.inset)
                    .border(if (focused) 2.dp else 1.dp, if (focused) look.brand else look.surfaceBorder, Shapes.control)
                    .heightIn(min = 52.dp)
                    .padding(start = 16.dp, end = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (icon != null) Icon(icon, null, Modifier.size(20.dp), tint = look.inkMuted)
                Box(Modifier.weight(1f)) {
                    if (value.isEmpty()) Text(hint, color = look.inkMuted, style = Type.base, maxLines = 1)
                    field()
                }
                if (password) {
                    RoundButton(
                        if (seen) Icons.VisibilityOff else Icons.Visibility,
                        stringResource(if (seen) R.string.login_hide_password else R.string.login_show_password),
                        { seen = !seen },
                        frosted = false,
                    )
                } else if (clears && value.isNotEmpty()) {
                    RoundButton(Icons.Close, stringResource(R.string.library_clear), { onChange("") }, frosted = false)
                }
            }
        }
    }
}
