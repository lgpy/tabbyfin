package io.github.lgpy.tabbyfin.ui

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R
import kotlinx.coroutines.delay

/** How long the copy button shows its tick, as the desktop's does. */
private const val COPIED_FOR = 1_500L

/** A code to read off and copy: large monospace characters in an inset, with a copy button. */
@Composable
fun CodeBlock(code: String, modifier: Modifier = Modifier) {
    val look = look
    val context = LocalContext.current
    var copied by remember(code) { mutableStateOf(false) }
    LaunchedEffect(copied) {
        if (copied) {
            delay(COPIED_FOR)
            copied = false
        }
    }
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 76.dp)
            .clip(Shapes.control)
            .background(look.inset)
            .border(1.dp, look.surfaceBorder, Shapes.control)
            .padding(start = 16.dp, end = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            code,
            Modifier.weight(1f).semantics { contentDescription = code },
            color = look.ink,
            style = Type.title.copy(fontFamily = FontFamily.Monospace, fontWeight = FontWeight.SemiBold),
            textAlign = TextAlign.Center,
            maxLines = 1,
        )
        // A television has nowhere to paste it.
        if (!tv) {
            RoundButton(
                if (copied) Icons.Check else Icons.ContentCopy,
                stringResource(if (copied) R.string.widget_copied else R.string.widget_copy_code),
                {
                    context.getSystemService(ClipboardManager::class.java)
                        ?.setPrimaryClip(ClipData.newPlainText(code, code))
                    copied = true
                },
                size = 48.dp,
                iconSize = 22.dp,
                frosted = false,
            )
        }
    }
}
