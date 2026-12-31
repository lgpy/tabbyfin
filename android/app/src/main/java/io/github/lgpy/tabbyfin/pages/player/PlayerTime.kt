package io.github.lgpy.tabbyfin.pages.player

import java.util.Locale

/** `1:02:03` or `4:05`, as the app's timestamps read. */
fun timestamp(ms: Long): String {
    val secs = (ms.coerceAtLeast(0)) / 1000
    val h = secs / 3600
    val m = (secs / 60) % 60
    val s = secs % 60
    return if (h > 0) String.format(Locale.ROOT, "%d:%02d:%02d", h, m, s)
    else String.format(Locale.ROOT, "%d:%02d", m, s)
}

/** The seek step as the labels name it: `10`, not `10.0`. */
fun stepText(seconds: Double): String =
    if (seconds == seconds.toLong().toDouble()) seconds.toLong().toString()
    else String.format(Locale.ROOT, "%.1f", seconds)
