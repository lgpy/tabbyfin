package io.github.lgpy.tabbyfin.pages.player

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import io.github.lgpy.tabbyfin.bridge.Subtitle
import io.github.lgpy.tabbyfin.bridge.SubtitleColor
import io.github.lgpy.tabbyfin.bridge.SubtitleFrame
import io.github.lgpy.tabbyfin.bridge.Subtitles
import io.github.lgpy.tabbyfin.ui.OverVideo
import io.github.lgpy.tabbyfin.ui.VideoCorners

/**
 * The player's subtitles over the picture, in the user's colour and frame, at the chosen size
 * and height, clear of the bottom controls while they show.
 */
@Composable
fun PlayerSubtitles(
    subtitles: Subtitles,
    color: SubtitleColor,
    frame: SubtitleFrame,
    scale: Float,
    position: Int,
    clearBottomPx: Int,
    modifier: Modifier = Modifier,
) {
    val pictures by produceState<List<ImageBitmap?>>(emptyList(), subtitles.shown) {
        value = withContext(Dispatchers.Default) {
            subtitles.shown.map { cue -> if (cue is Subtitle.Picture) cue.toImageBitmap() else null }
        }
    }
    val measurer = rememberTextMeasurer()
    val ink = if (color == SubtitleColor.YELLOW) OverVideo.SubtitleYellow else OverVideo.SubtitleWhite
    Box(
        modifier
            .fillMaxSize()
            .windowInsetsPadding(WindowInsets.safeDrawing),
    ) {
        Canvas(Modifier.fillMaxSize()) {
            val video = fitRect(size.width, size.height, subtitles.aspect)
            if (video.width <= 0f || video.height <= 0f) return@Canvas
            val lift = video.height * (100f - position.coerceIn(0, 100)) / 100f
            val base = video.bottom - video.height * (22f / 720f) - lift - clearBottomPx.coerceAtLeast(0)
            val text = subtitles.shown.filterIsInstance<Subtitle.Text>().joinToString("\n") { it.text }
            if (text.isNotEmpty()) {
                val fontSizePx = (video.height * (55f / 720f) * scale).coerceAtLeast(14.dp.toPx())
                val style = TextStyle(
                    color = ink,
                    fontSize = fontSizePx.toSp(),
                    lineHeight = (fontSizePx * 1.22f).toSp(),
                    textAlign = TextAlign.Center,
                )
                val wrap = (video.width * 0.9f).roundToInt().coerceAtLeast(1)
                val layout = measurer.measure(
                    AnnotatedString(text),
                    style = style,
                    constraints = Constraints(maxWidth = wrap),
                )
                val textWidth = layout.size.width.toFloat()
                val textHeight = layout.size.height.toFloat()
                val left = video.left + (video.width - textWidth) / 2f
                val top = base - textHeight
                val origin = Offset(left, top)
                when (frame) {
                    SubtitleFrame.BOX -> {
                        val padX = fontSizePx * 0.3f
                        val padY = fontSizePx * 0.1f
                        drawRoundRect(
                            color = OverVideo.SubtitleBox,
                            topLeft = Offset(left - padX, top - padY),
                            size = Size(textWidth + 2f * padX, textHeight + 2f * padY),
                            cornerRadius = CornerRadius(VideoCorners.subtitle.toPx()),
                        )
                        drawText(layout, color = ink, topLeft = origin)
                    }
                    SubtitleFrame.OUTLINE -> {
                        val outline = (fontSizePx * 3f / 55f).coerceAtLeast(1.dp.toPx())
                        drawText(
                            layout,
                            color = OverVideo.SubtitleShadow,
                            topLeft = origin + Offset(outline * 1.5f, outline * 1.5f),
                        )
                        drawText(
                            layout,
                            color = Color.Black,
                            topLeft = origin,
                            drawStyle = Stroke(
                                width = outline * 2f,
                                cap = StrokeCap.Round,
                                join = StrokeJoin.Round,
                            ),
                        )
                        drawText(layout, color = ink, topLeft = origin)
                    }
                }
            }
            subtitles.shown.forEachIndexed { index, cue ->
                if (cue !is Subtitle.Picture) return@forEachIndexed
                val image = pictures.getOrNull(index) ?: return@forEachIndexed
                val width = cue.wide * video.width
                if (width <= 0f) return@forEachIndexed
                val height = if (cue.high > 0f) {
                    cue.high * video.height
                } else {
                    width * cue.height.toFloat() / cue.width.coerceAtLeast(1u).toFloat()
                }
                if (height <= 0f) return@forEachIndexed
                val x = video.left + cue.left * video.width
                val y = video.top + cue.top * video.height - lift - clearBottomPx.coerceAtLeast(0)
                drawImage(
                    image = image,
                    srcOffset = IntOffset.Zero,
                    srcSize = IntSize(image.width, image.height),
                    dstOffset = IntOffset(x.roundToInt(), y.roundToInt()),
                    dstSize = IntSize(width.roundToInt().coerceAtLeast(1), height.roundToInt().coerceAtLeast(1)),
                    filterQuality = FilterQuality.Low,
                )
            }
        }
    }
}

/** The largest rectangle of `aspect` centred in the view; the whole view when unknown. */
private fun fitRect(width: Float, height: Float, aspect: Float): androidx.compose.ui.geometry.Rect {
    if (aspect <= 0f) return androidx.compose.ui.geometry.Rect(0f, 0f, width, height)
    val w = if (width > height * aspect) height * aspect else width
    val h = if (width > height * aspect) height else width / aspect
    val left = (width - w) / 2f
    val top = (height - h) / 2f
    return androidx.compose.ui.geometry.Rect(left, top, left + w, top + h)
}

private fun Subtitle.Picture.toImageBitmap(): ImageBitmap? {
    val w = width.toInt()
    val h = height.toInt()
    if (w <= 0 || h <= 0 || rgba.size < w * h * 4) return null
    val pixels = IntArray(w * h)
    for (i in pixels.indices) {
        val at = i * 4
        val r = rgba[at].toInt() and 0xFF
        val g = rgba[at + 1].toInt() and 0xFF
        val b = rgba[at + 2].toInt() and 0xFF
        val a = rgba[at + 3].toInt() and 0xFF
        pixels[i] = (a shl 24) or (r shl 16) or (g shl 8) or b
    }
    return android.graphics.Bitmap.createBitmap(pixels, w, h, android.graphics.Bitmap.Config.ARGB_8888).asImageBitmap()
}
