package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.TextStyle

/** The pastels behind a person's initials, the same ones the other shells pick from. */
private val Pastels = listOf(
    Color(0xffc396e7),
    Color(0xff9a8ee9),
    Color(0xffec9ab0),
    Color(0xff8fd3b6),
    Color(0xfff2b48c),
)

/** The inks' own pastel foreground, in either theme. */
private val AvatarInk = Color(0xff1d1230)

/** A person's picture, or their initials on the pastel picked for their name. */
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
            Text(initials, color = AvatarInk, style = textStyle)
        }
    }
}
