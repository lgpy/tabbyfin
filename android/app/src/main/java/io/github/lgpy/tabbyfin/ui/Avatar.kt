package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.bridge.avatarColour

/** The pastels behind a person's initials, the same ones the other shells pick from. */
private val Pastels = listOf(
    Color(0xffc396e7),
    Color(0xff9a8ee9),
    Color(0xffec9ab0),
    Color(0xff8fd3b6),
    Color(0xfff2b48c),
)
private val PastelInk = Color(0xff1d1230)

/** A person's picture, or their initials on the pastel their name picks. */
@Composable
fun Avatar(
    picture: String?,
    initials: String,
    index: Int,
    modifier: Modifier = Modifier,
    shape: Shape = Shapes.card,
    textStyle: TextStyle = Type.xl,
) {
    Box(modifier.clip(shape), contentAlignment = Alignment.Center) {
        if (picture != null) {
            Picture(picture, Modifier.matchParentSize(), scale = ContentScale.Crop)
        } else {
            Box(Modifier.matchParentSize().background(Pastels[Math.floorMod(index, Pastels.size)]))
            Text(initials, color = PastelInk, style = textStyle)
        }
    }
}

/** A person as a pastel circle with their initial: decoration, named by the row around it. */
@Composable
fun Avatar(
    name: String,
    modifier: Modifier = Modifier,
    size: Dp = 36.dp,
    style: TextStyle = if (size >= 36.dp) Type.base else Type.xs,
) {
    val initial = remember(name) { name.trim().firstOrNull()?.uppercase() ?: "?" }
    val colour = remember(name) { avatarColour(name).toInt() }
    Avatar(null, initial, colour, modifier.size(size).clearAndSetSemantics {}, CircleShape, style)
}