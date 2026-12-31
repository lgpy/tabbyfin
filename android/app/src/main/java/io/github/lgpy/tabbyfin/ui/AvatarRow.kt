package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * A group to join: members' avatars, its name, who's in it and what it's doing, and an action at
 * the end that is part of the row's own press.
 */
@Composable
fun AvatarRow(
    names: List<String>,
    title: String,
    subtitle: String,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    status: Color? = null,
    action: String? = null,
) {
    val look = look
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .focusRing(Shapes.card)
            .clip(Shapes.card)
            .background(look.inset)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label }
            .padding(horizontal = 12.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val faces = names.take(3)
        if (faces.size > 1) {
            Row(horizontalArrangement = Arrangement.spacedBy(0.dp)) {
                for (face in faces) {
                    Box(Modifier.clip(CircleShape).border(2.dp, look.inset, CircleShape)) {
                        Avatar(face, size = 32.dp)
                    }
                }
            }
        } else {
            Avatar(faces.firstOrNull() ?: title, size = 40.dp)
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = Type.base, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (status != null) {
                    Box(Modifier.size(8.dp).clip(CircleShape).background(status))
                }
                Text(subtitle, color = look.inkMuted, style = Type.xs, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
        if (action != null) {
            Box(
                Modifier
                    .clip(RoundedCornerShape(10.dp))
                    .background(look.brand)
                    .padding(horizontal = 12.dp, vertical = 6.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(action, color = look.brandForeground, style = Type.sm, fontWeight = FontWeight.SemiBold)
            }
        }
    }
}

/** A person in a list that isn't a list of buttons: an avatar, their name and an optional aside. */
@Composable
fun PersonRow(name: String, aside: String? = null, modifier: Modifier = Modifier) {
    val look = look
    Row(
        modifier.fillMaxWidth().heightIn(min = 36.dp).padding(horizontal = 16.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Avatar(name, size = 28.dp)
        Text(name, style = Type.base, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (aside != null) Text(aside, color = look.inkMuted, style = Type.xs)
    }
}
