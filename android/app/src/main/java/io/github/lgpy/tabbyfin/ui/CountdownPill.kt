package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.minimumInteractiveComponentSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/**
 * A pill with the brand's fill: its [label] and [icon], then a ring closing clockwise from the
 * top as [progress] goes to 1 (no ring when it's null). At least 48 points high to press.
 */
@Composable
fun CountdownPill(
    label: String,
    icon: ImageVector,
    progress: Float?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val touches = remember { MutableInteractionSource() }
    val pressed by touches.collectIsPressedAsState()
    Box(
        modifier
            .minimumInteractiveComponentSize()
            .height(48.dp)
            .alpha(if (enabled) 1f else 0.5f)
            .focusRing(CircleShape)
            .clip(CircleShape)
            .clickable(
                interactionSource = touches,
                indication = null,
                enabled = enabled,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier
                .clip(CircleShape)
                .background(if (pressed) OverVideo.Brand.copy(alpha = 0.88f) else OverVideo.Brand)
                .height(44.dp)
                .padding(start = 16.dp, end = if (progress != null) 6.dp else 16.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                label,
                color = OverVideo.BrandForeground,
                style = Type.base,
                maxLines = 1,
            )
            if (progress != null) {
                Box(Modifier.size(28.dp), contentAlignment = Alignment.Center) {
                    Ring(progress)
                    Icon(icon, null, Modifier.size(16.dp), tint = OverVideo.BrandForeground)
                }
            } else {
                Icon(icon, null, Modifier.size(20.dp), tint = OverVideo.BrandForeground)
            }
        }
    }
}

@Composable
private fun Ring(progress: Float) {
    val fraction = progress.coerceIn(0f, 1f)
    Canvas(Modifier.size(28.dp)) {
        val stroke = 2.dp.toPx()
        val arc = Size(size.width - stroke, size.height - stroke)
        val topLeft = Offset(stroke / 2f, stroke / 2f)
        drawArc(
            color = OverVideo.BrandForeground.copy(alpha = 0.2f),
            startAngle = -90f,
            sweepAngle = 360f,
            useCenter = false,
            topLeft = topLeft,
            size = arc,
            style = Stroke(stroke, cap = StrokeCap.Round),
        )
        drawArc(
            color = OverVideo.BrandForeground,
            startAngle = -90f,
            sweepAngle = 360f * fraction,
            useCenter = false,
            topLeft = topLeft,
            size = arc,
            style = Stroke(stroke, cap = StrokeCap.Round),
        )
    }
}
