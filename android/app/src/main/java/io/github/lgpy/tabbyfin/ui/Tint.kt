package io.github.lgpy.tabbyfin.ui

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import coil3.imageLoader
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import coil3.request.allowHardware
import coil3.toBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** How large a poster is read for its colour. */
private const val READ = 64
private const val BINS = 24

/** The contrast text asks for on what it's written on. */
private const val READABLE = 4.6f

/**
 * The hue a poster is most of, or `null` for one that is mostly grey: its page then keeps the
 * app's own colours.
 */
suspend fun hueOf(context: Context, poster: String): Float? {
    val request = ImageRequest.Builder(context).data(poster).size(READ).allowHardware(false).build()
    val image = (context.imageLoader.execute(request) as? SuccessResult)?.image ?: return null
    return withContext(Dispatchers.Default) { hueOf(image.toBitmap()) }
}

private fun hueOf(picture: Bitmap): Float? {
    val weights = FloatArray(BINS)
    val hues = FloatArray(BINS)
    val hsv = FloatArray(3)
    val pixels = IntArray(picture.width * picture.height)
    picture.getPixels(pixels, 0, picture.width, 0, 0, picture.width, picture.height)
    for (pixel in pixels) {
        android.graphics.Color.colorToHSV(pixel, hsv)
        val (hue, saturation, value) = hsv
        // Greys and near blacks have a hue in name only.
        if (saturation < 0.3f || value < 0.2f) continue
        val bin = (hue / 360 * BINS).toInt().coerceIn(0, BINS - 1)
        val weight = saturation * saturation * value
        weights[bin] += weight
        hues[bin] += hue * weight
    }
    val best = weights.indices.maxBy { weights[it] }
    return if (weights[best] < pixels.size * 0.006f) null else hues[best] / weights[best]
}

/** This look with [hue] in the place of lavender. Lightness stays as it is, so everything reads as well. */
fun Look.tinted(hue: Float): Look = if (dark) {
    val on = Color.hsl(hue, 0.55f, 0.1f)
    copy(
        backdropTop = Color.hsl(hue, 0.4f, 0.06f),
        backdropBottom = Color.hsl(hue, 0.4f, 0.13f),
        surface = Color.hsl(hue, 0.32f, 0.125f),
        surfaceBorder = Color.hsl(hue, 0.3f, 0.21f),
        inset = Color.hsl(hue, 0.34f, 0.085f),
        insetHover = Color.hsl(hue, 0.3f, 0.165f),
        ink = Color.hsl(hue, 0.4f, 0.96f),
        inkMuted = Color.hsl(hue, 0.2f, 0.7f),
        brand = readable(hue, 0.82f, 0.7f, 0.02f, on),
        brandForeground = on,
        track = Color.hsl(hue, 0.3f, 0.21f),
    )
} else {
    copy(
        backdropTop = Color.hsl(hue, 0.6f, 0.975f),
        backdropBottom = Color.hsl(hue, 0.55f, 0.905f),
        surface = Color.hsl(hue, 0.7f, 0.99f),
        surfaceBorder = Color.hsl(hue, 0.4f, 0.86f),
        inset = Color.hsl(hue, 0.5f, 0.96f),
        insetHover = Color.hsl(hue, 0.5f, 0.925f),
        ink = Color.hsl(hue, 0.35f, 0.12f),
        inkMuted = Color.hsl(hue, 0.2f, 0.35f),
        brand = readable(hue, 0.66f, 0.42f, -0.02f, Color.White),
        brandForeground = Color.White,
        track = Color.hsl(hue, 0.35f, 0.84f),
    )
}

/** The hue at [lightness], moved by [step] until [on] can be read on it: yellow is lighter than blue. */
private fun readable(hue: Float, saturation: Float, lightness: Float, step: Float, on: Color): Color {
    var light = lightness
    while (light in 0.1f..0.95f) {
        val colour = Color.hsl(hue, saturation, light)
        if (contrast(colour, on) >= READABLE) return colour
        light += step
    }
    return Color.hsl(hue, saturation, light.coerceIn(0f, 1f))
}

private fun contrast(a: Color, b: Color): Float {
    val (low, high) = listOf(a.luminance(), b.luminance()).sorted()
    return (high + 0.05f) / (low + 0.05f)
}

/** Part of the way from one look to another, for a page's colours to come in. */
fun lerp(from: Look, to: Look, t: Float): Look = when (t) {
    0f -> from
    1f -> to
    else -> to.copy(
        backdropTop = lerp(from.backdropTop, to.backdropTop, t),
        backdropBottom = lerp(from.backdropBottom, to.backdropBottom, t),
        surface = lerp(from.surface, to.surface, t),
        surfaceBorder = lerp(from.surfaceBorder, to.surfaceBorder, t),
        inset = lerp(from.inset, to.inset, t),
        insetHover = lerp(from.insetHover, to.insetHover, t),
        ink = lerp(from.ink, to.ink, t),
        inkMuted = lerp(from.inkMuted, to.inkMuted, t),
        brand = lerp(from.brand, to.brand, t),
        brandForeground = lerp(from.brandForeground, to.brandForeground, t),
        track = lerp(from.track, to.track, t),
    )
}

/** A picture's address with the picture [px] wide: cards ask for theirs no wider than a card. */
fun String.wide(px: Int): String = replace(Regex("fillWidth=\\d+"), "fillWidth=$px")
