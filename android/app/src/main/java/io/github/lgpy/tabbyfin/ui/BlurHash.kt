package io.github.lgpy.tabbyfin.ui

import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import android.graphics.Bitmap
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.pow

private const val DIGITS = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz#$%*+,-.:;=?@[]^_{|}~"

/** A blurhash (blurha.sh) as a small picture to stretch, or `null` if it isn't one. */
fun blurHashImage(hash: String, width: Int = 20, height: Int = 30): ImageBitmap? {
    fun number(from: Int, until: Int) = hash.substring(from, until).fold(0) { sum, c -> sum * 83 + DIGITS.indexOf(c) }
    if (hash.length < 6 || hash.any { it !in DIGITS }) return null
    val size = number(0, 1)
    val across = size % 9 + 1
    val down = size / 9 + 1
    if (hash.length != 4 + 2 * across * down) return null
    val most = (number(1, 2) + 1) / 166f
    val waves = Array(across * down) { i ->
        if (i == 0) {
            val average = number(2, 6)
            floatArrayOf(linear(average shr 16), linear(average shr 8 and 255), linear(average and 255))
        } else {
            val value = number(4 + i * 2, 6 + i * 2)
            floatArrayOf(wave(value / (19 * 19), most), wave(value / 19 % 19, most), wave(value % 19, most))
        }
    }
    val pixels = IntArray(width * height) { at ->
        val x = at % width
        val y = at / width
        val sum = FloatArray(3)
        for (j in 0 until down) for (i in 0 until across) {
            val basis = (cos(PI * x * i / width) * cos(PI * y * j / height)).toFloat()
            for (c in 0..2) sum[c] += waves[j * across + i][c] * basis
        }
        (0xff shl 24) or (gamma(sum[0]) shl 16) or (gamma(sum[1]) shl 8) or gamma(sum[2])
    }
    return Bitmap.createBitmap(pixels, width, height, Bitmap.Config.ARGB_8888).asImageBitmap()
}

private fun wave(digit: Int, most: Float): Float {
    val value = (digit - 9) / 9f
    return value * abs(value) * most
}

private fun linear(value: Int): Float {
    val v = value / 255f
    return if (v <= 0.04045f) v / 12.92f else ((v + 0.055f) / 1.055f).pow(2.4f)
}

private fun gamma(value: Float): Int {
    val v = value.coerceIn(0f, 1f)
    val shown = if (v <= 0.0031308f) v * 12.92f else 1.055f * v.pow(1 / 2.4f) - 0.055f
    return (shown * 255 + 0.5f).toInt()
}
