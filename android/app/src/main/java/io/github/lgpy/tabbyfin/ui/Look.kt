package io.github.lgpy.tabbyfin.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.text.selection.TextSelectionColors
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.lgpy.tabbyfin.pages.settings.applyApplicationLocales
import io.github.lgpy.tabbyfin.pages.settings.localizedConfiguration
import io.github.lgpy.tabbyfin.pages.settings.localizedContext
import io.github.lgpy.tabbyfin.bridge.SettingsTheme
import io.github.lgpy.tabbyfin.pages.settings.rememberDeviceSettings
import io.github.lgpy.tabbyfin.pages.settings.rememberSystemLanguage

/** The colours of docs/DESIGN.md, the same values as the desktop's `theme.rs`. */
@Immutable
data class Look(
    val dark: Boolean,
    val backdropTop: Color,
    val backdropBottom: Color,
    val surface: Color,
    val surfaceBorder: Color,
    val inset: Color,
    val insetHover: Color,
    val ink: Color,
    val inkMuted: Color,
    val brand: Color,
    val brandForeground: Color,
    val warning: Color,
    val danger: Color,
    val success: Color,
    /** A main action that deletes. */
    val dangerAction: Color,
    val dangerForeground: Color,
    /** The page under a sheet or a dialog. */
    val scrim: Color,
    /** What a slider hasn't filled. */
    val track: Color,
    /** The light the mascot sits in. */
    val glow: Color,
    /** Animations are off. */
    val still: Boolean = false,
) {
    /** The see-through surface of controls over a picture. */
    val frost get() = surface.copy(alpha = 0.82f)

    val backdrop get() = Brush.verticalGradient(listOf(backdropTop, backdropBottom))

    companion object {
        val Dark = Look(
            dark = true,
            backdropTop = Color(0xff0e0b16),
            backdropBottom = Color(0xff1d1633),
            surface = Color(0xff1a1526),
            surfaceBorder = Color(0xff2c2440),
            inset = Color(0xff120e1b),
            insetHover = Color(0xff221b31),
            ink = Color(0xfff4f0fa),
            inkMuted = Color(0xffa89fbb),
            brand = Color(0xffc396e7),
            brandForeground = Color(0xff1d1230),
            warning = Color(0xfffacc15),
            danger = Color(0xfff87171),
            success = Color(0xff4ade80),
            dangerAction = Color(0xfff87171),
            dangerForeground = Color(0xff1d1230),
            scrim = Color.Black.copy(alpha = 0.59f),
            track = Color(0xff2c2440),
            glow = Color(0xffc396e7).copy(alpha = 0.38f),
        )
        val Light = Look(
            dark = false,
            backdropTop = Color(0xfffcfaff),
            backdropBottom = Color(0xffeee6fa),
            surface = Color(0xffffffff),
            surfaceBorder = Color(0xffe8e0f4),
            inset = Color(0xfff8f5fc),
            insetHover = Color(0xfff0eaf9),
            ink = Color(0xff1f182b),
            inkMuted = Color(0xff605770),
            brand = Color(0xff7b4fb0),
            brandForeground = Color.White,
            warning = Color(0xffeab308),
            danger = Color(0xffef4444),
            success = Color(0xff22c55e),
            dangerAction = Color(0xffdc2626),
            dangerForeground = Color.White,
            scrim = Color.Black.copy(alpha = 0.43f),
            track = Color(0xffe8e0f4),
            glow = Color(0xffc396e7).copy(alpha = 0.3f),
        )

        /** Over a video: dark in either theme. */
        val OverVideo = Dark.copy(track = Color.White.copy(alpha = 0.2f))

        /** The brand over a picture, and a progress bar's track there, in either theme. */
        val PictureBrand = Color(0xffc396e7)
        val PictureTrack = Color.White.copy(alpha = 0.27f)
    }
}

/** The type scale. Text follows the phone's own size setting. */
object Type {
    val xs = style(12)
    val sm = style(14)
    val base = style(16)
    val lg = style(18)
    val xl = style(20)
    val xxl = style(24)

    /** A picture's title. */
    val title = style(34).copy(fontWeight = FontWeight.SemiBold)

    private fun style(size: Int) = TextStyle(fontSize = size.sp, lineHeight = (size * 1.25f).sp)
}

object Shapes {
    val card = RoundedCornerShape(12.dp)
    val control = RoundedCornerShape(16.dp)
    val panel = RoundedCornerShape(22.dp)
    val sheet = RoundedCornerShape(topStart = 22.dp, topEnd = 22.dp)
}

private val LocalLook = staticCompositionLocalOf { Look.Dark }

/** The look here: `look.ink`. */
val look: Look
    @Composable @ReadOnlyComposable get() = LocalLook.current

/** Whether the theme chosen in Settings, or the phone's own, is the dark one. */
@Composable
fun darkTheme(): Boolean = when (rememberDeviceSettings().theme) {
    // A television hardly ever says it's dark, and is watched in the dark.
    SettingsTheme.SYSTEM -> tv || isSystemInDarkTheme()
    SettingsTheme.DARK -> true
    SettingsTheme.LIGHT -> false
}

/** Draws [content] in [look]: a card that's dark in either theme, a page in its poster's colours. */
@Composable
fun Wear(look: Look, content: @Composable () -> Unit) = CompositionLocalProvider(
    LocalLook provides look,
    LocalContentColor provides look.ink,
    LocalTextSelectionColors provides TextSelectionColors(look.brand, look.brand.copy(alpha = 0.35f)),
    content = content,
)

/** Draws [content] in [look], or in the theme and text size the settings choose, in the chosen
 * interface language. */
@Composable
fun Themed(look: Look? = null, content: @Composable () -> Unit) {
    val settings = rememberDeviceSettings()
    val base = look ?: if (darkTheme()) Look.Dark else Look.Light
    val drawn = if (base.still || !settings.animations) base.copy(still = true) else base
    val context = LocalContext.current
    val systemLanguage = rememberSystemLanguage()
    val language = settings.language ?: systemLanguage
    LaunchedEffect(settings.language) { applyApplicationLocales(context, settings.language) }
    // The screen's own: it turns, and a window is resized, without the activity starting again.
    val screen = LocalConfiguration.current
    val localized = remember(context, screen, language) { localizedContext(context, screen, language) }
    val configuration = remember(screen, language) { localizedConfiguration(screen, language) }
    val density = LocalDensity.current
    val scaled = remember(density, settings.textSize) {
        settings.textSize?.let { percent ->
            androidx.compose.ui.unit.Density(density.density, percent.toInt() / 100f)
        } ?: density
    }
    CompositionLocalProvider(
        LocalContext provides localized,
        LocalConfiguration provides configuration,
        LocalDensity provides scaled,
        LocalLook provides drawn,
        LocalContentColor provides drawn.ink,
        LocalTextStyle provides Type.base,
        LocalTextSelectionColors provides TextSelectionColors(drawn.brand, drawn.brand.copy(alpha = 0.35f)),
        content = content,
    )
}
