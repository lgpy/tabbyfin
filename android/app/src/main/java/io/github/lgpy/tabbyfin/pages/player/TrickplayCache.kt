package io.github.lgpy.tabbyfin.pages.player

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import io.github.lgpy.tabbyfin.Signed
import io.github.lgpy.tabbyfin.bridge.BridgeException
import io.github.lgpy.tabbyfin.bridge.TrickplaySlot
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * The seek preview's trickplay sheets: decoded while a drag needs them, the last two kept and
 * the oldest freed. One cache lives per playing item and source.
 */
class TrickplayCache {
    private val sheets = LinkedHashMap<UInt, Bitmap>(4, 0.75f, true)

    /** The tile [slot] points at, decoded and cropped from its sheet, or `null` if unavailable. */
    suspend fun tile(signed: Signed, slot: TrickplaySlot): ImageBitmap? {
        val width = slot.widthPx.toInt()
        val height = slot.heightPx.toInt()
        val left = slot.leftPx.toInt()
        val top = slot.topPx.toInt()
        if (width <= 0 || height <= 0 || left < 0 || top < 0) return null
        val sheet = sheets[slot.sheet] ?: load(signed, slot.sheet) ?: return null
        if (left + width > sheet.width || top + height > sheet.height) return null
        return Bitmap.createBitmap(sheet, left, top, width, height).asImageBitmap()
    }

    private suspend fun load(signed: Signed, sheet: UInt): Bitmap? {
        val bytes = try {
            signed.live.trickplaySheet(sheet)
        } catch (_: BridgeException) {
            return null
        }
        if (bytes.isEmpty()) return null
        val bitmap = withContext(Dispatchers.Default) {
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        } ?: return null
        sheets[sheet] = bitmap
        while (sheets.size > KEEP_SHEETS) {
            val eldest = sheets.entries.first()
            eldest.value.recycle()
            sheets.remove(eldest.key)
        }
        return bitmap
    }

    fun clear() {
        sheets.values.forEach { it.recycle() }
        sheets.clear()
    }

    private companion object {
        const val KEEP_SHEETS = 2
    }
}
