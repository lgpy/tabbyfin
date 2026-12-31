package io.github.lgpy.tabbyfin.system

import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Fetches an item's cover in the app, so no picture address reaches the system's media controls. */
internal object Artwork {
    private const val TIMEOUT_MS = 8000
    private const val MAX_BYTES = 4 * 1024 * 1024

    suspend fun fetch(url: String): ByteArray? = withContext(Dispatchers.IO) {
        if (!url.startsWith("http://") && !url.startsWith("https://")) return@withContext null
        val connection = try {
            URL(url).openConnection() as? HttpURLConnection
        } catch (_: IOException) {
            null
        } ?: return@withContext null
        try {
            connection.connectTimeout = TIMEOUT_MS
            connection.readTimeout = TIMEOUT_MS
            connection.instanceFollowRedirects = true
            if (connection.responseCode !in 200..299) return@withContext null
            connection.inputStream.use { input ->
                val out = ByteArrayOutputStream()
                val buffer = ByteArray(16 * 1024)
                while (true) {
                    val read = input.read(buffer)
                    if (read < 0) break
                    if (out.size() + read > MAX_BYTES) return@withContext null
                    out.write(buffer, 0, read)
                }
                out.toByteArray()
            }
        } catch (_: IOException) {
            null
        } finally {
            connection.disconnect()
        }
    }
}
