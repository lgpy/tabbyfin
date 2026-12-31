package io.github.lgpy.tabbyfin.ui

import androidx.compose.ui.graphics.Shape
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.minimumInteractiveComponentSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** What a button is for. A view has one [Main] action. */
enum class Kind { Main, Quiet, Danger }

/**
 * A written button. [note] is said more quietly at its end ("12m left"), and [progress], 0 to 1,
 * darkens its left part.
 */
@Composable
fun Button(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    icon: ImageVector? = null,
    kind: Kind = Kind.Main,
    enabled: Boolean = true,
    busy: Boolean = false,
    note: String? = null,
    progress: Float? = null,
) {
    val look = look
    val (fill, ink) = when (kind) {
        Kind.Main -> look.brand to look.brandForeground
        Kind.Quiet -> look.surface to look.ink
        Kind.Danger -> look.dangerAction to look.dangerForeground
    }
    Row(
        modifier
            .focusRing(Shapes.control)
            .alpha(if (enabled) 1f else 0.5f)
            .clip(Shapes.control)
            .background(fill)
            .then(if (kind == Kind.Quiet) Modifier.border(1.dp, look.surfaceBorder, Shapes.control) else Modifier)
            .drawBehind {
                if (progress != null) {
                    drawRect(
                        Color.Black.copy(alpha = if (look.dark) 0.18f else 0.24f),
                        size = Size(size.width * progress.coerceIn(0f, 1f), size.height),
                    )
                }
            }
            .clickable(enabled && !busy, role = Role.Button, onClick = onClick)
            .heightIn(min = 48.dp)
            .padding(horizontal = 20.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (busy) {
            Spinner(20.dp, ink)
        } else if (icon != null) {
            Icon(icon, null, Modifier.size(24.dp), tint = ink)
        }
        Text(
            text,
            color = ink,
            style = Type.base,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        // The note has the room the words leave, at the end of it.
        if (note != null) {
            Text(
                note,
                Modifier.weight(1f),
                color = ink.copy(alpha = 0.8f),
                style = Type.xs,
                textAlign = TextAlign.End,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** A round button that is only an icon: [label] names it to a screen reader. */
@Composable
fun RoundButton(
    icon: ImageVector,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 40.dp,
    iconSize: Dp = 22.dp,
    /** On a ground of its own, for over a picture. */
    frosted: Boolean = true,
    enabled: Boolean = true,
    /** Lit, for a toggle that's on; `null` for what isn't a toggle. */
    on: Boolean? = null,
    shape: Shape = CircleShape,
) {
    val look = look
    Box(
        modifier
            .minimumInteractiveComponentSize()
            .size(size)
            .alpha(if (enabled) 1f else 0.4f)
            .focusRing(shape)
            .clip(shape)
            .then(if (frosted) Modifier.background(look.surface).border(1.dp, look.surfaceBorder, shape) else Modifier)
            .clickable(enabled, role = Role.Button, onClick = onClick)
            .semantics {
                contentDescription = label
                if (on != null) selected = on
            },
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, null, Modifier.size(iconSize), tint = if (on == true) look.brand else look.ink)
    }
}

/** A choice among a few, or a filter: filled with the brand while it's [chosen]. */
@Composable
fun Pill(
    text: String,
    chosen: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    icon: ImageVector? = null,
    /** At its end: a menu's arrow, a cross that clears it. */
    trailing: ImageVector? = null,
    enabled: Boolean = true,
) {
    val look = look
    val ink = if (chosen) look.brandForeground else look.ink
    Row(
        modifier
            .alpha(if (enabled) 1f else 0.45f)
            .minimumInteractiveComponentSize()
            .focusRing(CircleShape)
            .clip(CircleShape)
            .background(if (chosen) look.brand else look.surface)
            .then(if (chosen) Modifier else Modifier.border(1.dp, look.surfaceBorder, CircleShape))
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics {
                selected = chosen
                if (!enabled) disabled()
            }
            .heightIn(min = 36.dp)
            .padding(horizontal = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) Icon(icon, null, Modifier.size(18.dp), tint = ink)
        Text(text, color = ink, style = Type.sm, maxLines = 1)
        if (trailing != null) Icon(trailing, null, Modifier.size(18.dp), tint = ink)
    }
}
