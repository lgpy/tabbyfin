package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

/** What is drawn over a video: the player's dark palette in either theme (docs/DESIGN.md). */
object OverVideo {
    val Backdrop: Color = Color.Black
    /** The darkest backdrop, which the bars' scrims are shades of. */
    private val night = Look.Dark.backdropTop
    val Scrim: Color = night.copy(alpha = 179f / 255f)
    val ScrimStrong: Color = night.copy(alpha = 204f / 255f)
    val Veil: Color = night.copy(alpha = 64f / 255f)
    val SheetBackdrop: Color = night.copy(alpha = 140f / 255f)
    /** A floating card or preview label over the picture. */
    val Surface: Color = night.copy(alpha = 204f / 255f)
    /** A small label or a control's ground. */
    val SurfaceSubtle: Color = night.copy(alpha = 128f / 255f)
    val Foreground: Color = Look.Dark.ink
    val MutedForeground: Color = Look.Dark.inkMuted
    val Brand: Color = Look.Dark.brand
    val BrandForeground: Color = Look.Dark.brandForeground
    val MenuSurface: Color = Look.Dark.surface
    val MenuBorder: Color = Look.Dark.surfaceBorder
    val RoundHover: Color = Color.White.copy(alpha = 0.16f)
    val QuietOutline: Color = Color.White.copy(alpha = 0.2f)
    /** Chapter ticks and the preview's outline: white at 60%. */
    val Mark: Color = Color.White.copy(alpha = 0.6f)
    /** The seek and volume tracks, unfilled. */
    val SeekTrack: Color = Color.White.copy(alpha = 0.2f)
    /** How much of the seek track is buffered. */
    val Buffered: Color = Color.White.copy(alpha = 0.27f)
    /** A warning over the picture. */
    val Danger: Color = Look.Dark.danger
    /** Text subtitles in yellow, from the settings. */
    val SubtitleYellow: Color = Color(0xFFFFE14D)
    val SubtitleWhite: Color = Color.White
    /** The box behind boxed subtitles, and the outline's shadow. */
    val SubtitleBox: Color = Color.Black.copy(alpha = 0xB0 / 255f)
    val SubtitleShadow: Color = Color.Black.copy(alpha = 0.5f)
    val Shadow: Color = Color.Black.copy(alpha = 110f / 255f)
}

/** The corners of the player's own pieces, in the sizes the egui player draws. */
object VideoCorners {
    val pill = 22.dp
    val still = 6.dp
    val preview = 4.dp
    val subtitle = 4.dp
    val badge = 6.dp
}

object VideoShapes {
    val pill = RoundedCornerShape(VideoCorners.pill)
    val still = RoundedCornerShape(VideoCorners.still)
    val preview = RoundedCornerShape(VideoCorners.preview)
    val subtitle = RoundedCornerShape(VideoCorners.subtitle)
    val badge = RoundedCornerShape(VideoCorners.badge)
}
