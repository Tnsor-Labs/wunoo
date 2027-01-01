package app.wunoo.ui

import android.view.HapticFeedbackConstants
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import androidx.compose.ui.util.lerp
import app.wunoo.Crossing
import app.wunoo.Goods
import app.wunoo.R
import app.wunoo.say
import kotlinx.coroutines.delay
import uniffi.wunoo.Player
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.PI
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * What goes from one device to another is seen to go there: it leaves its card, flies to the
 * other one and lands beside the name of that device. What is to play there waits in that place
 * until it does, and then grows out of it.
 */
class Air {
    /** On its way. Devices have the names of [Air.name]. */
    class Flight(
        val from: String, val to: String, val start: Rect, val art: ImageBitmap?, val icon: Int,
        /** It is the cover, and is to play there. */
        val plays: Boolean,
        val title: String = "",
        /** What was on the other device when it left. */
        val before: Player? = null,
    ) {
        /** Nothing came of it, and it goes back to where it was. */
        var turns by mutableStateOf(false)
        /** It is there again. */
        var home by mutableStateOf(false)

        /** Where it is now. */
        @Volatile var place = start

        /** Whether that is what plays there now. Another device may call it something else. */
        fun begun(now: Player?) = now?.playing == true &&
            (now.title == title || before?.playing != true || before.id != now.id || before.title != now.title)
    }

    /** A cover that somebody has in the hand, to take what plays on [from] to another device. */
    class Held(val from: String, val player: Player, val start: Rect, val art: ImageBitmap?) {
        /** The finger. */
        var at by mutableStateOf(start.center)
        /** The device it is over, if that can take it. */
        var over by mutableStateOf<String?>(null)
        /** It was let go there, and waits for its flight. */
        var given by mutableStateOf(false)
        /** It was let go anywhere else, and goes back to its place. */
        var turns by mutableStateOf(false)
        /** It is there again. */
        var home by mutableStateOf(false)
        /** Where it is now. */
        var place = start
    }

    var held by mutableStateOf<Held?>(null)
        private set
    /** The cards of those who could take something now. */
    val cards = HashMap<String, Rect>()
    /** What the cards say above all. */
    val called = HashMap<String, String>()

    fun lift(from: String, player: Player): Boolean {
        val start = covers[from] ?: return false
        if (held != null || aloft.isNotEmpty() || cards.keys.none { it != from }) return false
        held = Held(from, player, start, arts[from])
        return true
    }

    /** Whether it is over another device than before. */
    fun carry(to: Offset): Boolean {
        val h = held ?: return false
        h.at = to
        val over = cards.entries.find { (name, card) -> name != h.from && card.contains(to) }?.key
        return (over != h.over).also { h.over = over } && over != null
    }

    /** Who gets it, if anybody. */
    fun drop(): String? {
        val h = held?.takeIf { !it.given && !it.turns } ?: return null
        if (h.over != null) h.given = true else h.turns = true
        return h.over
    }

    fun rest() {
        held = null
    }

    // As it is now, for each device that has a card.
    val covers = HashMap<String, Rect>()
    val arts = HashMap<String, ImageBitmap?>()
    val players = HashMap<String, Player?>()
    /** Of the icon. Also asked for by others than the page. */
    val homes = ConcurrentHashMap<String, Rect>()

    val aloft = mutableStateListOf<Flight>()
    /** Has arrived, and does not play yet. */
    val guests = mutableStateMapOf<String, Flight>()
    /** How many have arrived. */
    val landings = mutableStateMapOf<String, Int>()

    fun begin(c: Crossing) {
        val (from, to) = name(c.from) to name(c.to)
        if (c.what == null) {
            // It only comes back if it was seen to go.
            aloft.find { it.plays && it.from == to && it.to == from }?.let { it.turns = true }
                ?: guests[from]?.takeIf { it.from == to }?.let(::back)
            return
        }
        val plays = c.what == Goods.Plays
        // Two devices may both say so. And nothing goes where nobody sees it arrive.
        if (homes[to] == null || aloft.any { it.from == from && it.to == to } || (plays && guests[to]?.from == from)) return
        val icon = when (c.what) {
            Goods.Plays -> R.drawable.ic_play
            Goods.Files -> R.drawable.ic_file
            Goods.Page -> R.drawable.ic_show
            Goods.Text -> R.drawable.ic_message
        }
        // What does not play stands back a little.
        val size = if (players[from]?.playing == false) BACK else 1f
        // Somebody has brought it there.
        val brought = held?.takeIf { plays && it.given && it.from == from }
        val start = brought?.place ?: (if (plays) covers[from] else null)?.let { Rect(it.center - Offset(it.width, it.height) * (size / 2), it.size * size) }
            ?: homes[from] ?: return
        aloft += Flight(from, to, start, if (plays) arts[from] else null, icon, plays, c.title, players[to])
        if (brought != null) rest()
    }

    private fun back(f: Flight) {
        guests.remove(f.to)
        val start = homes[f.to] ?: return
        if (homes[f.from] != null) aloft += Flight(f.to, f.from, start, f.art, f.icon, false)
    }

    fun land(f: Flight) {
        aloft -= f
        landings[f.to] = (landings[f.to] ?: 0) + 1
        if (f.plays) guests[f.to] = f
    }

    /** Where that is which comes here from another device, if it can be seen: what opens for it can open out of there. */
    fun coming(from: String) = aloft.find { it.plays && it.from == from && it.to.isEmpty() }?.place ?: homes[""].takeIf { guests[""]?.from == from }

    /** The card of that device is no longer there. */
    fun forget(device: String) {
        for (m in listOf(covers, arts, homes, players, cards, called)) m.remove(device)
    }

    companion object {
        /** The size of a cover that does not play, compared to one that does. */
        const val BACK = .94f

        /** Of a device, or of this phone. */
        fun name(id: String?) = id.orEmpty()
    }
}

val LocalAir = staticCompositionLocalOf { Air() }

/** Where it is on the page, also if it is moved or cut off. */
fun LayoutCoordinates.place() = Rect(positionInRoot(), size.toSize())

/** The corners of covers, unless they are small. */
val ROUND = 20.dp
private const val ALOFT = 520
private val Swing = CubicBezierEasing(.45f, 0f, .15f, 1f)

/** Everything that is in the air, over all the rest. */
@Composable
fun Flights(air: Air) {
    for (f in air.aloft) key(f) { Flying(air, f) }
    air.held?.let { key(it) { Carried(air, it) } }
}

/** How long it waits for somebody to take it. */
private const val PATIENCE = 1500L

@Composable
private fun Carried(air: Air, h: Air.Held) {
    val t = remember { Animatable(0f) }
    LaunchedEffect(h.turns) {
        if (!h.turns) {
            t.animateTo(1f, tween(200))
            return@LaunchedEffect
        }
        t.animateTo(0f, tween(ALOFT / 2, easing = Swing))
        h.home = true
        repeat(2) { withFrameNanos { } }
        air.rest()
    }
    LaunchedEffect(h.given) {
        if (!h.given) return@LaunchedEffect
        delay(PATIENCE)
        h.turns = true
    }
    val p = palette
    val (fill, ink) = if (h.from.isEmpty()) p.here to p.onHere else p.there to p.onThere
    val icon = painterResource(R.drawable.ic_play)
    val draws = remember { Drawn() }
    Canvas(Modifier.fillMaxSize()) {
        val a = t.value
        // Small enough to see what is behind it, and above the finger.
        val k = min(1f, 116.dp.toPx() / max(h.start.width, h.start.height))
        val small = h.start.size * k
        val w = lerp(h.start.width, small.width, a)
        val high = lerp(h.start.height, small.height, a)
        val c = lerp(h.start.center, h.at - Offset(0f, small.height * .55f), a)
        h.place = Rect(Offset(c.x - w / 2, c.y - high / 2), Size(w, high))
        with(draws) { cover(h.place, h.art, icon, fill, ink, a) }
    }
    // What happens if one lets go now: over the cover, where the finger does not hide it.
    val to = h.over?.takeIf { !h.given && !h.turns } ?: return
    val (ground, word) = if (to.isEmpty()) p.here to p.onHere else p.there to p.onThere
    val round = RoundedCornerShape(50)
    Txt(
        if (to.isEmpty()) say("Continue here") else say("Continue on {}", air.called[to].orEmpty()),
        Modifier.fillMaxSize().layout { m, c ->
            val gap = 8.dp.roundToPx()
            val line = m.measure(Constraints(maxWidth = c.maxWidth - 2 * gap))
            val k = min(1f, 116.dp.toPx() / max(h.start.width, h.start.height))
            layout(c.maxWidth, c.maxHeight) {
                val top = h.at.y - h.start.height * k * 1.05f
                line.place(
                    (h.at.x - line.width / 2f).roundToInt().coerceIn(gap, max(gap, c.maxWidth - gap - line.width)),
                    // At the top of the screen it is below the finger.
                    (if (top - gap - line.height > 24.dp.toPx()) top - gap - line.height else h.at.y + 40.dp.toPx()).roundToInt(),
                )
            }
        }.background(ground, round).border(2.dp, word, round).padding(18.dp, 9.dp),
        Type.strong, word, 1,
    )
}

/** A cover that is over everything else, or the sign of what flies. */
private class Drawn {
    private val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
    private val edge = Path()

    /** [high]: how far above the rest it is, from 0 to 1. */
    fun DrawScope.cover(at: Rect, art: ImageBitmap?, icon: Painter, fill: Color, ink: Color, high: Float) {
        val (w, h) = at.size
        val c = at.center
        val round = min(min(w, h) / 5, ROUND.toPx())
        paint.color = fill.toArgb()
        paint.setShadowLayer(18.dp.toPx() * high, 0f, 8.dp.toPx() * high, 0x59000000)
        drawIntoCanvas { it.nativeCanvas.drawRoundRect(at.left, at.top, at.right, at.bottom, round, round, paint) }
        if (art != null) {
            edge.rewind()
            edge.addRoundRect(RoundRect(at, CornerRadius(round)))
            // The middle of it, as much as fits.
            val k = max(w / art.width, h / art.height)
            clipPath(edge) {
                withTransform({
                    translate(c.x - art.width * k / 2, c.y - art.height * k / 2)
                    scale(k, k, Offset.Zero)
                }) { drawImage(art) }
            }
        } else {
            val side = min(w, h) * .6f
            translate(c.x - side / 2, c.y - side / 2) {
                with(icon) { draw(Size(side, side), colorFilter = ColorFilter.tint(ink)) }
            }
        }
    }
}

@Composable
private fun Flying(air: Air, f: Air.Flight) {
    val t = remember { Animatable(0f) }
    val view = LocalView.current
    LaunchedEffect(f.turns) {
        if (!f.turns) {
            t.animateTo(1f, tween(ALOFT, easing = Swing))
            air.land(f)
            view.performHapticFeedback(HapticFeedbackConstants.CONFIRM)
            return@LaunchedEffect
        }
        view.performHapticFeedback(HapticFeedbackConstants.REJECT)
        t.animateTo(0f, tween(ALOFT * 3 / 4, easing = Swing))
        // What was left behind is seen again before this is gone.
        f.home = true
        repeat(2) { withFrameNanos { } }
        air.aloft -= f
    }
    val p = palette
    val icon = painterResource(f.icon)
    val draws = remember { Drawn() }
    // The colour of the device it is going to.
    val (fill, ink) = if (f.to.isEmpty()) p.here to p.onHere else p.there to p.onThere
    Canvas(Modifier.fillMaxSize()) {
        val a = t.value
        val end = air.homes[f.to] ?: f.start
        // Up from one card and down onto the other, which also makes it a little larger.
        val high = sin(a * PI).toFloat()
        val w = lerp(f.start.width, end.width, a) * (1 + .12f * high)
        val h = lerp(f.start.height, end.height, a) * (1 + .12f * high)
        // It swings out to where there is more room.
        val side = if ((f.start.center.x + end.center.x) / 2 < size.width / 2) 1 else -1
        val c = lerp(f.start.center, end.center, a) + Offset(side * 56.dp.toPx() * high, 0f)
        val at = Rect(Offset(c.x - w / 2, c.y - h / 2), Size(w, h))
        f.place = at
        with(draws) { cover(at, f.art, icon, fill, ink, high) }
    }
}
