package io.github.lgpy.tabbyfin.ui

import android.provider.Settings
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.pow
import kotlin.math.sin
import kotlin.random.Random

/*
 * Mewdusa, the jellycat from the app icon. It traces the 2000×2000 drawings in
 * packaging/mascot/ with the desktop's points and motion (crates/rune-shell/src/ui/mascot.rs):
 * the head pulses and bobs, the tentacles wave, and now and then it blinks or flicks an ear.
 */

/** What the mascot is doing. */
enum class Face {
    /** Cute or evil, as it happens. */
    Loading,
    Cute,

    /** Its eyes shut: there's no connection. */
    Asleep,

    /** Scratching its head: nothing here, or something went wrong. */
    Confused,
}

private const val TAU = (2 * PI).toFloat()

/** Seconds after which the pose repeats exactly. */
private const val CYCLE = 90f
private const val STEP_NANOS = 33_000_000L

/** The drawings' frame, with room above for the ears at the top of the bob. */
private const val FRAME_X = -40f
private const val FRAME_Y = -110f
private const val FRAME = 2080f

private const val SWAY = 126f
private const val BOB = 46f
private const val SQUASH = 0.045f
private val BODY_CENTER = Offset(980f, 600f)
private const val BLINK_LENGTH = 0.24f
private const val BLINK_EVERY = 3.6f
private const val FLICK_LENGTH = 0.55f
private const val FLICK_EVERY = 5f

private val BODY = Color(0xffc396e7)
private val EAR_INNER = Color(0xff8a63a9)
private val TENTACLE_TOP = Color(0xffbd97e7)
private val TENTACLE_BOTTOM = Color(0xff9a8ee9)
private val BLUSH = Color(0xffe08ce0).copy(alpha = 0.13f)
private val QUESTION = Color(0xffdd7a93)

private const val TENTACLE_WIDTH = 134f
private const val MOUTH_WIDTH = 26f
private const val LID_WIDTH = 34f
private const val QUESTION_WIDTH = 72f

private fun points(vararg xy: Float) = List(xy.size / 2) { Offset(xy[2 * it], xy[2 * it + 1]) }

/** The head's outline without the ears. */
private val HEAD = points(
    350f, 470f, 372f, 360f, 430f, 262f, 505f, 205f, 570f, 160f, 650f, 122f, 730f, 94f, 850f, 70f, 970f, 64f,
    1090f, 64f, 1170f, 73f, 1250f, 86f, 1330f, 104f, 1400f, 170f, 1470f, 262f, 1495f, 350f, 1513f, 410f,
    1549f, 475f, 1640f, 550f, 1725f, 600f, 1783f, 650f, 1834f, 725f, 1855f, 825f, 1851f, 875f, 1830f, 925f,
    1782f, 975f, 1678f, 1025f, 1575f, 1052f, 1489f, 1072f, 1330f, 1083f, 1090f, 1093f, 890f, 1091f,
    650f, 1080f, 410f, 1053f, 290f, 1028f, 210f, 997f, 146f, 950f, 116f, 900f, 111f, 850f, 117f, 800f,
    134f, 750f, 171f, 700f, 262f, 650f, 320f, 600f, 341f, 550f, 348f, 500f,
)

/** An ear at rest and flicked. Its foot is inside the head and stays put. */
private class Ear(val up: List<Offset>, val flicked: List<Offset>, val innerUp: List<Offset>, val innerFlicked: List<Offset>)

private val EARS = listOf(
    Ear(
        points(312f, 190f, 522f, 192f, 580f, 178f, 515f, 420f, 362f, 462f, 334f, 330f),
        points(268f, 350f, 522f, 192f, 580f, 178f, 515f, 420f, 362f, 462f, 305f, 420f),
        points(356f, 256f, 458f, 275f, 406f, 405f),
        points(332f, 352f, 466f, 284f, 402f, 420f),
    ),
    Ear(
        points(1275f, 108f, 1335f, 118f, 1495f, 66f, 1506f, 190f, 1505f, 385f, 1505f, 430f, 1390f, 330f),
        points(1275f, 108f, 1335f, 118f, 1612f, 250f, 1560f, 325f, 1515f, 395f, 1505f, 430f, 1390f, 330f),
        points(1337f, 172f, 1447f, 130f, 1420f, 275f),
        points(1345f, 182f, 1545f, 242f, 1440f, 300f),
    ),
)

/** A tentacle from under the head to its tip, where in the wave it starts, and how far its tip swings. */
private class Tentacle(val points: List<Offset>, val phase: Float, val sway: Float = SWAY)

private val TENTACLES = listOf(
    Tentacle(points(487f, 1000f, 480f, 1150f, 472f, 1290f, 450f, 1385f, 400f, 1452f, 320f, 1500f, 220f, 1517f, 128f, 1507f), 0f),
    Tentacle(points(752f, 1000f, 756f, 1200f, 764f, 1450f, 780f, 1640f, 778f, 1730f, 772f, 1795f), 0.8f),
    Tentacle(points(1012f, 1000f, 1022f, 1200f, 1050f, 1460f, 1085f, 1620f, 1120f, 1715f, 1143f, 1770f), 1.6f),
    Tentacle(points(1227f, 1000f, 1245f, 1200f, 1295f, 1360f, 1370f, 1500f, 1460f, 1620f, 1585f, 1745f), 2.4f),
    Tentacle(points(1427f, 1000f, 1462f, 1200f, 1500f, 1290f, 1560f, 1350f, 1660f, 1380f, 1750f, 1365f, 1815f, 1330f, 1858f, 1285f), 3.2f),
)

/** The confused face's last tentacle, which curls back up and scratches the head. */
private val SCRATCHING = Tentacle(
    points(
        1430f, 980f, 1470f, 1030f, 1530f, 1105f, 1590f, 1180f, 1670f, 1245f, 1760f, 1255f,
        1850f, 1215f, 1895f, 1140f, 1900f, 1060f, 1860f, 975f, 1790f, 905f, 1700f, 855f,
    ),
    3.2f,
    0.35f * SWAY,
)

/** From here on it's painted again over the head. */
private const val SCRATCHING_FRONT = 6

private val EYES = listOf(Offset(686f, 621f) to 106f, Offset(1228f, 544f) to 111f)
private val LIDS = listOf(points(572f, 647f, 680f, 607f, 798f, 625f), points(1115f, 583f, 1230f, 539f, 1342f, 514f))
private val MOUTH = listOf(
    points(932f, 790f, 957f, 747.5f, 982f, 705f),
    points(982f, 705f, 994f, 690f, 1010f, 700f),
    points(1010f, 700f, 1044f, 727.5f, 1078f, 755f),
)

/** The evil eyes keep only what's below these. */
private val BROWS = listOf(points(560f, 573f, 815f, 592f), points(1095f, 569f, 1355f, 460f))
private val EVIL_MOUTH = listOf(
    points(895f, 718f, 888f, 770f, 915f, 798f, 945f, 796f),
    points(945f, 796f, 972f, 794f, 985f, 770f, 990f, 745f),
    points(990f, 745f, 1000f, 775f, 1025f, 795f, 1055f, 790f),
    points(1055f, 790f, 1090f, 786f, 1112f, 760f, 1106f, 730f),
    points(1106f, 730f, 1104f, 712f, 1095f, 700f, 1088f, 690f),
)
private val QUESTION_HOOK = listOf(
    points(1744f, 134f, 1786f, 104f, 1862f, 108f, 1891f, 192f),
    points(1891f, 192f, 1908f, 250f, 1852f, 292f, 1790f, 293f),
    points(1790f, 293f, 1752f, 294f, 1735f, 302f, 1726f, 322f),
)

/** Where the mascot is at one moment. */
private class Pose(time: Float?, asleep: Boolean) {
    private val turn = time?.let { it * TAU }
    val phase = turn
    private val pulse = turn?.let(::sin) ?: 0f
    val bob = turn?.let { -BOB * sin(it - 0.6f) } ?: 0f
    val across = 1 - SQUASH * pulse
    val up = 1 + SQUASH * pulse
    val low = (bob + BOB) / (2 * BOB)
    val float = turn?.let { 16 * sin(it - 1.6f) } ?: 0f

    /** How open the eyes are; 0 is shut. */
    val eyes = if (asleep) 0f else time?.let(::blink) ?: 1f
    val ears = if (time == null) {
        floatArrayOf(0f, 0f)
    } else {
        val droop = 0.07f * (0.5f + 0.5f * sin(turn!! - 1))
        flicks(time).also { for (i in 0..1) it[i] = (it[i] + droop).coerceAtMost(1f) }
    }
}

/** One blink at a random moment in each slot: the eyes squash, close, and open again. */
private fun blink(time: Float): Float {
    val slot = floor(time / BLINK_EVERY)
    val at = slot * BLINK_EVERY + 0.4f + chance(slot.toInt()) * (BLINK_EVERY - BLINK_LENGTH - 0.8f)
    val u = (time - at) / BLINK_LENGTH
    return when {
        u !in 0f..1f -> 1f
        u < 0.25f -> 1 - u / 0.25f * 0.65f
        u < 0.7f -> 0f
        else -> 0.35f + (u - 0.7f) / 0.3f * 0.65f
    }
}

/** One ear's flick in each slot, now and then both: out, back, and a smaller second one. */
private fun flicks(time: Float): FloatArray {
    val slot = floor(time / FLICK_EVERY)
    val at = slot * FLICK_EVERY + 1 + chance(slot.toInt() xor 0xf11c) * (FLICK_EVERY - FLICK_LENGTH - 1.5f)
    val u = (time - at) / FLICK_LENGTH
    if (u !in 0f..1f) return floatArrayOf(0f, 0f)
    val amount = sin(u * TAU).pow(2) * if (u < 0.5f) 1f else 0.55f
    val pick = chance(slot.toInt() xor 0xea25)
    return floatArrayOf(if (pick < 0.55f) amount else 0f, if (pick >= 0.45f) amount else 0f)
}

/** A repeatable number in 0..1 for [n]. */
private fun chance(n: Int) = Random(n).nextFloat()

/** Whether the phone's animations are on. */
@Composable
fun animated(): Boolean {
    val context = LocalContext.current
    val off = remember { Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f }
    return !off && !look.still
}

/** The mascot in a square. With animations off it holds still. */
@Composable
fun Mascot(face: Face, modifier: Modifier = Modifier, size: Dp = 96.dp) {
    val moves = animated()
    val evil = remember(face) { face == Face.Loading && Random.nextBoolean() }
    val time by produceState<Float?>(null, moves) {
        var last = 0L
        // 30 a second is smooth enough for something this size.
        while (moves) withFrameNanos { now ->
            if (now - last >= STEP_NANOS) {
                last = now
                value = (now / 1e9 % CYCLE).toFloat()
            }
        }
    }
    Canvas(modifier.size(size)) {
        val unit = this.size.width / FRAME
        scale(unit, unit, Offset.Zero) {
            translate(-FRAME_X, -FRAME_Y) { mascot(Pose(time, face == Face.Asleep), face == Face.Confused, evil) }
        }
    }
}

private fun DrawScope.mascot(pose: Pose, confused: Boolean, evil: Boolean) {
    val shadow = Size(2 * (500 + 140 * pose.low), 60f)
    drawOval(Color.Black.copy(alpha = 0.08f + 0.1f * pose.low), Offset(990 - shadow.width / 2, 1885f), shadow)
    translate(0f, pose.bob) {
        for (tentacle in if (confused) TENTACLES.dropLast(1) else TENTACLES) limb(tentacle, pose.phase)
        if (confused) limb(SCRATCHING, pose.phase)
        scale(pose.across, pose.up, BODY_CENTER) { head(pose, confused, evil) }
        if (confused) {
            val front = smooth(wave(SCRATCHING, pose.phase), closed = false, from = SCRATCHING_FRONT)
            drawPath(front, TENTACLE_BOTTOM, style = stroke(TENTACLE_WIDTH))
            scale(pose.across, pose.up, BODY_CENTER) {
                translate(0f, pose.float) {
                    drawPath(cubics(QUESTION_HOOK), QUESTION, style = stroke(QUESTION_WIDTH))
                    drawCircle(QUESTION, 54f, Offset(1680f, 439f))
                }
            }
        }
    }
}

private fun DrawScope.head(pose: Pose, confused: Boolean, evil: Boolean) {
    drawPath(smooth(HEAD, closed = true), BODY)
    EARS.forEachIndexed { i, ear ->
        rounded(toward(ear.up, ear.flicked, pose.ears[i]), 40f, BODY)
        rounded(toward(ear.innerUp, ear.innerFlicked, pose.ears[i]), 30f, EAR_INNER)
    }
    for ((middle, across, down) in listOf(Triple(Offset(626f, 801f), 155f, 95f), Triple(Offset(1338f, 681f), 145f, 88f))) {
        for (layer in 0..5) {
            val shrink = 1 - layer * 0.14f
            val size = Size(2 * across * shrink, 2 * down * shrink)
            drawOval(BLUSH, middle - Offset(size.width / 2, size.height / 2), size)
        }
    }
    if (pose.eyes == 0f) {
        for (lid in LIDS) drawPath(quadratics(listOf(lid)), Color.White, style = stroke(LID_WIDTH))
    } else {
        EYES.forEachIndexed { i, (middle, radius) ->
            scale(1f, pose.eyes, middle) {
                if (evil) {
                    clipPath(below(BROWS[i])) { drawCircle(Color.White, radius, middle) }
                } else {
                    drawCircle(Color.White, radius, middle)
                }
            }
        }
    }
    val mouth = if (evil && !confused) cubics(EVIL_MOUTH) else quadratics(MOUTH)
    drawPath(mouth, Color.White, style = stroke(MOUTH_WIDTH))
}

private fun DrawScope.limb(tentacle: Tentacle, phase: Float?) {
    val shade = Brush.verticalGradient(
        listOf(TENTACLE_TOP, TENTACLE_BOTTOM),
        startY = tentacle.points.minOf { it.y } - TENTACLE_WIDTH / 2,
        endY = tentacle.points.maxOf { it.y } + TENTACLE_WIDTH / 2,
    )
    drawPath(smooth(wave(tentacle, phase), closed = false), shade, style = stroke(TENTACLE_WIDTH))
}

/** Each point swings across the tentacle, the tip most and the root not at all, after the ones before it. */
private fun wave(tentacle: Tentacle, phase: Float?): List<Offset> {
    val points = tentacle.points
    if (phase == null) return points
    return points.mapIndexed { i, point ->
        val along = points[(i + 1).coerceAtMost(points.lastIndex)] - points[(i - 1).coerceAtLeast(0)]
        val length = hypot(along.x, along.y).coerceAtLeast(1f)
        val far = i / points.lastIndex.toFloat()
        val swing = tentacle.sway * far.pow(1.3f) * sin(phase - far * 2.4f + tentacle.phase)
        point + Offset(-along.y / length * swing, along.x / length * swing)
    }
}

/** A smooth line through [points] (Catmull-Rom), from the point [from] on. */
private fun smooth(points: List<Offset>, closed: Boolean, from: Int = 0) = Path().apply {
    fun at(i: Int) = if (closed) points[i.mod(points.size)] else points[i.coerceIn(0, points.lastIndex)]
    moveTo(at(from).x, at(from).y)
    for (i in from until if (closed) points.size else points.lastIndex) {
        val a = at(i) + (at(i + 1) - at(i - 1)) / 6f
        val b = at(i + 1) - (at(i + 2) - at(i)) / 6f
        val end = at(i + 1)
        cubicTo(a.x, a.y, b.x, b.y, end.x, end.y)
    }
    if (closed) close()
}

private fun quadratics(curves: List<List<Offset>>) = Path().apply {
    moveTo(curves[0][0].x, curves[0][0].y)
    for ((_, bend, end) in curves) quadraticTo(bend.x, bend.y, end.x, end.y)
}

private fun cubics(curves: List<List<Offset>>) = Path().apply {
    moveTo(curves[0][0].x, curves[0][0].y)
    for ((_, a, b, end) in curves) cubicTo(a.x, a.y, b.x, b.y, end.x, end.y)
}

/** Everything below the line through two points. */
private fun below(brow: List<Offset>) = Path().apply {
    val (a, b) = brow
    val slope = (b.y - a.y) / (b.x - a.x)
    moveTo(a.x - 200, a.y - 200 * slope)
    lineTo(b.x + 200, b.y + 200 * slope)
    lineTo(b.x + 200, b.y + 600 + abs(slope) * 200)
    lineTo(a.x - 200, a.y + 600 + abs(slope) * 200)
    close()
}

private fun toward(up: List<Offset>, flicked: List<Offset>, flick: Float) = up.zip(flicked) { a, b -> a + (b - a) * flick }

private fun DrawScope.rounded(points: List<Offset>, rounding: Float, color: Color) {
    val path = Path().apply {
        moveTo(points[0].x, points[0].y)
        points.drop(1).forEach { lineTo(it.x, it.y) }
        close()
    }
    drawPath(path, color)
    drawPath(path, color, style = stroke(rounding))
}

private fun stroke(width: Float) = Stroke(width, cap = StrokeCap.Round, join = StrokeJoin.Round)
