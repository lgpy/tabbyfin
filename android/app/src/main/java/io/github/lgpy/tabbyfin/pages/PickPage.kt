package io.github.lgpy.tabbyfin.pages

import androidx.activity.compose.BackHandler
import androidx.annotation.StringRes
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import io.github.lgpy.tabbyfin.LocalNavigator
import io.github.lgpy.tabbyfin.LocalSigned
import io.github.lgpy.tabbyfin.R
import io.github.lgpy.tabbyfin.bridge.Card
import io.github.lgpy.tabbyfin.bridge.PickMood
import io.github.lgpy.tabbyfin.bridge.PickedFilm
import io.github.lgpy.tabbyfin.load
import io.github.lgpy.tabbyfin.pageEnd
import io.github.lgpy.tabbyfin.topRoom
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Face
import io.github.lgpy.tabbyfin.ui.Failed
import io.github.lgpy.tabbyfin.ui.Icons
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.Loading
import io.github.lgpy.tabbyfin.ui.Mascot
import io.github.lgpy.tabbyfin.ui.Motion
import io.github.lgpy.tabbyfin.ui.Picture
import io.github.lgpy.tabbyfin.ui.Pill
import io.github.lgpy.tabbyfin.ui.Side
import io.github.lgpy.tabbyfin.ui.TrackSlider
import io.github.lgpy.tabbyfin.ui.Type
import io.github.lgpy.tabbyfin.ui.clock
import io.github.lgpy.tabbyfin.ui.look
import io.github.lgpy.tabbyfin.ui.now
import io.github.lgpy.tabbyfin.ui.wide
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sign
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

private const val MINUTE = 60_000L
private const val QUARTER = 15 * MINUTE

/** The least and the most time there can be to watch in, in quarters of an hour. */
private const val LEAST = 4
private const val MOST = 20

private val PickMood.words: Int
    @StringRes get() = when (this) {
        PickMood.ANY -> R.string.pick_mood_any
        PickMood.FUNNY -> R.string.pick_mood_funny
        PickMood.TENSE -> R.string.pick_mood_tense
        PickMood.COSY -> R.string.pick_mood_cosy
        PickMood.STRANGE -> R.string.pick_mood_strange
        PickMood.CRY -> R.string.pick_mood_cry
    }

/** *Pick for me*: when it's to be over and what it's to be like, then three films to choose from. */
@Composable
fun PickPage() {
    val films = load("film-picks", live = false) { filmPicks() }
    var quarters by rememberSaveable { mutableIntStateOf(MOST) }
    var moodName by rememberSaveable { mutableStateOf(PickMood.ANY.name) }
    var dealt by rememberSaveable { mutableStateOf(false) }
    val mood = PickMood.valueOf(moodName)
    val all = films.value
    // The end is on a quarter of an hour, and moves on with the clock only once the page is asked again.
    val opened = rememberSaveable { System.currentTimeMillis() }
    val end = (opened / QUARTER + quarters) * QUARTER
    val room = (end - now()).coerceAtLeast(0)
    BackHandler(dealt) { dealt = false }
    when {
        all == null -> films.problem?.let { Failed(it, films::retry) } ?: Loading()
        else -> {
            val minutes = room / MINUTE
            val fits = remember(all, mood, minutes) { all.count(mood, room.toULong()).toInt() }
            if (dealt && fits > 0) {
                // Dealt once for what was asked: the clock moving on doesn't change the cards.
                val hand = remember(all, mood, quarters) { all.deal(mood, room.toULong()) }
                Hand(hand, stringResource(R.string.pick_asked, stringResource(mood.words), clock(end)))
            } else {
                Question(
                    quarters,
                    { quarters = it },
                    clock(end),
                    room,
                    // Only the moods there's a film for.
                    remember(all) { all.moods() },
                    mood,
                    { moodName = it.name },
                    fits,
                ) { dealt = true }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Question(
    quarters: Int,
    onQuarters: (Int) -> Unit,
    end: String,
    room: Long,
    moods: List<PickMood>,
    mood: PickMood,
    onMood: (PickMood) -> Unit,
    fits: Int,
    onDeal: () -> Unit,
) {
    val look = look
    Column(Modifier.fillMaxSize().padding(bottom = pageEnd()), horizontalAlignment = Alignment.CenterHorizontally) {
        Column(
            Modifier.weight(1f).widthIn(max = 480.dp).verticalScroll(rememberScrollState()).padding(top = topRoom()).padding(horizontal = Side),
        ) {
            Box(
                Modifier.fillMaxWidth().height(170.dp).background(Brush.radialGradient(listOf(look.glow, Color.Transparent))),
                contentAlignment = Alignment.Center,
            ) { Mascot(Face.Cute, size = 128.dp) }
            Text(
                stringResource(R.string.pick_title),
                Modifier.fillMaxWidth().semantics { heading() },
                style = Type.xxl,
                fontWeight = FontWeight.SemiBold,
                textAlign = TextAlign.Center,
            )
            Row(Modifier.fillMaxWidth().padding(top = 28.dp), horizontalArrangement = Arrangement.SpaceBetween) {
                Text(stringResource(R.string.pick_finish), style = Type.lg, fontWeight = FontWeight.SemiBold)
                Text(end, color = look.brand, style = Type.lg, fontWeight = FontWeight.SemiBold)
            }
            fun quartersAt(part: Float) = LEAST + (part * (MOST - LEAST)).roundToInt()
            TrackSlider(
                (quarters - LEAST) / (MOST - LEAST).toFloat(),
                { onQuarters(quartersAt(it)) },
                { onQuarters(quartersAt(it)) },
                label = stringResource(R.string.pick_finish) + " " + end,
            )
            val minutes = (room / MINUTE).toInt()
            val length = if (minutes < 60) "${minutes}m" else "${minutes / 60}h ${minutes % 60}m"
            Text(stringResource(R.string.pick_room, clock(now()), length), color = look.inkMuted, style = Type.sm)
            Text(stringResource(R.string.pick_mood), Modifier.padding(top = 28.dp, bottom = 8.dp), style = Type.lg, fontWeight = FontWeight.SemiBold)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (each in moods) Pill(stringResource(each.words), each == mood, { onMood(each) })
            }
        }
        Text(
            if (fits > 0) pluralStringResource(R.plurals.pick_fit, fits, fits) else stringResource(R.string.pick_nothing),
            Modifier.padding(horizontal = Side, vertical = 12.dp),
            color = look.inkMuted,
            style = Type.sm,
            textAlign = TextAlign.Center,
        )
        Button(
            stringResource(R.string.pick_deal),
            onDeal,
            Modifier.widthIn(max = 480.dp).fillMaxWidth().padding(horizontal = Side),
            enabled = fits > 0,
        )
    }
}

/**
 * Three of [films] in a fan: the next one leans right and the one before leans left. A swipe brings
 * the one it uncovers to the front, and *Not this one* the next.
 */
@Composable
private fun Hand(films: List<PickedFilm>, asked: String) {
    val look = look
    val navigator = LocalNavigator.current
    val play = rememberPlay()
    val live = LocalSigned.current.live
    var away by rememberSaveable { mutableIntStateOf(0) }
    fun turn(by: Int) {
        // Next time it's offered later.
        if (by > 0) live.passPick(films[away].card.id)
        away = (away + by).mod(films.size)
    }
    val hand = listOf(0, 1, -1).take(films.size).map { films[(away + it).mod(films.size)] }
    val first = hand.first().card
    Column(Modifier.fillMaxSize().padding(top = topRoom(), bottom = pageEnd()), horizontalAlignment = Alignment.CenterHorizontally) {
        Text(asked, Modifier.padding(horizontal = 64.dp), color = look.inkMuted, style = Type.sm, textAlign = TextAlign.Center)
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().padding(vertical = 28.dp), contentAlignment = Alignment.Center) {
            val width = minOf(maxWidth * 0.64f, maxHeight * (2f / 3))
            hand.forEachIndexed { place, (card) ->
                key(card.id) {
                    FanCard(card, place, Modifier.widthIn(max = width), ::turn.takeIf { films.size > 1 }) { navigator.open(card) }
                }
            }
        }
        Column(Modifier.padding(horizontal = Side), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(
                first.title,
                Modifier.semantics { heading() },
                style = Type.xxl,
                fontWeight = FontWeight.SemiBold,
                textAlign = TextAlign.Center,
                maxLines = 2,
            )
            Text(
                listOfNotNull(first.line.ifEmpty { null }, first.left).joinToString(" \u00b7 "),
                Modifier.padding(top = 4.dp),
                color = look.inkMuted,
                style = Type.base,
            )
            Text(
                hand.first().why.orEmpty(),
                Modifier.padding(top = 6.dp, bottom = 20.dp),
                color = look.brand,
                style = Type.sm,
                fontWeight = FontWeight.SemiBold,
                textAlign = TextAlign.Center,
                // The card keeps its size, whatever there is to say of it.
                minLines = 2,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            val ends = stringResource(R.string.item_ends_note, clock(now() + (first.runtimeMs?.toLong() ?: 0)))
            Button(
                stringResource(R.string.item_play),
                { play(first) },
                Modifier.widthIn(max = 480.dp).fillMaxWidth(),
                icon = Icons.PlayArrow,
                note = ends,
            )
            Button(
                stringResource(R.string.pick_skip),
                { turn(1) },
                Modifier.widthIn(max = 480.dp).fillMaxWidth().padding(top = 10.dp),
                kind = Kind.Quiet,
                enabled = films.size > 1,
            )
        }
    }
}

/**
 * A dealt card: the first upright, the second and the third behind it, leaning to either side. The
 * first follows the finger, and let go far enough out it goes behind: [onTurn] gets 1 for a swipe to
 * the left and -1 for one to the right.
 */
@Composable
private fun FanCard(card: Card, place: Int, modifier: Modifier, onTurn: ((Int) -> Unit)?, onOpen: () -> Unit) {
    val still = look.still
    val motion = if (still) snap() else tween<Float>(Motion.CARD, easing = Motion.EaseOut)
    val turn by rememberUpdatedState(onTurn)
    val scope = rememberCoroutineScope()
    val fling = with(LocalDensity.current) { 400.dp.toPx() }
    var wide by remember { mutableFloatStateOf(1f) }
    var slide by remember { mutableFloatStateOf(0f) }
    var moving by remember { mutableStateOf<Job?>(null) }
    // On its way out it's still over the others, though the next is the first by now and can be swiped.
    var leaving by remember { mutableStateOf(false) }
    fun letGo(speed: Float) {
        val far = abs(slide) > wide * 0.25f || (abs(speed) > fling && speed.sign == slide.sign)
        val side = slide.sign
        leaving = far && !still
        if (far) turn?.invoke(-side.toInt())
        moving = scope.launch {
            // Out from over the others first, then back in under them.
            if (leaving) animate(slide, side * wide, speed, tween(Motion.QUICK, easing = Motion.EaseOut)) { at, _ -> slide = at }
            leaving = false
            animate(slide, 0f, animationSpec = motion) { at, _ -> slide = at }
        }
    }
    val drag = rememberDraggableState { slide += it }
    val lean by animateFloatAsState(floatArrayOf(0f, 9f, -9f)[place], motion, label = "lean")
    val size by animateFloatAsState(if (place == 0) 1f else 0.94f, motion, label = "size")
    val shape = RoundedCornerShape(20.dp)
    Box(
        modifier
            .zIndex(if (leaving) 1f else -place.toFloat())
            .onSizeChanged { wide = it.width.toFloat() }
            .then(
                if (place == 0 && onTurn != null) {
                    Modifier.draggable(
                        drag,
                        Orientation.Horizontal,
                        onDragStarted = {
                            moving?.cancel()
                            leaving = false
                        },
                        onDragStopped = { letGo(it) },
                    )
                } else {
                    Modifier
                },
            )
            .graphicsLayer {
                translationX = slide
                rotationZ = lean + slide / wide * 8f
                scaleX = size
                scaleY = size
                transformOrigin = TransformOrigin(0.5f, 1.1f)
            }
            .shadow(16.dp, shape)
            .clip(shape)
            .then(
                if (place == 0) {
                    Modifier.clickable(role = Role.Button, onClick = onOpen).semantics { contentDescription = card.title }
                } else {
                    Modifier
                },
            ),
    ) { Picture(card.poster?.wide(800), Modifier.fillMaxWidth().aspectRatio(2f / 3), card.blurHash) }
}
