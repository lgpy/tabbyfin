package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import io.github.lgpy.tabbyfin.R

/** One press of a settings stepper. */
enum class Step { Down, Up, Reset }

/**
 * A labelled value with a step down, a step up and, once the value has moved from its default, a
 * reset. Every control is a full touch target and names the value it changes.
 */
@Composable
fun StepperRow(
    text: String,
    value: String,
    moved: Boolean,
    onStep: (Step) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val look = look
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .alpha(if (enabled) 1f else 0.5f)
            .padding(horizontal = 16.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(text, color = look.ink, style = Type.base)
            Text(value, color = look.inkMuted, style = Type.sm)
        }
        RoundButton(
            Icons.Remove,
            stringResource(R.string.widget_decrease, text),
            { onStep(Step.Down) },
            frosted = false,
            enabled = enabled,
            size = 40.dp,
        )
        RoundButton(
            Icons.Add,
            stringResource(R.string.widget_increase, text),
            { onStep(Step.Up) },
            frosted = false,
            enabled = enabled,
            size = 40.dp,
        )
        if (moved) {
            RoundButton(
                Icons.RestartAlt,
                stringResource(R.string.widget_reset, text),
                { onStep(Step.Reset) },
                frosted = false,
                enabled = enabled,
                size = 40.dp,
            )
        }
    }
}

/** A small overline naming a section of a menu's rows. */
@Composable
fun SectionLabel(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).semantics { heading() },
        color = look.inkMuted,
        style = Type.xs,
        fontWeight = FontWeight.SemiBold,
    )
}
