package app.wunoo.ui

import app.wunoo.say
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.changedToUp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import app.wunoo.Wunoo
import app.wunoo.WunooState
import app.wunoo.isOnline
import app.wunoo.mine
import kotlin.math.hypot
import uniffi.wunoo.MouseButton
import android.os.SystemClock
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import app.wunoo.MainActivity
import kotlinx.coroutines.delay
import uniffi.wunoo.Msg
import uniffi.wunoo.SpecialKey

/** The phone as the computer's touchpad and keyboard. */
@Composable
fun TouchpadScreen(s: WunooState, modifier: Modifier = Modifier) {
    val p = palette
    val haptic = LocalHapticFeedback.current
    val density = LocalDensity.current.density
    val pc = s.computer
    if (pc == null) {
        Column(modifier.fillMaxSize().padding(32.dp), Arrangement.Center) {
            Txt(say("No computer yet"), style = Type.title)
            Txt(say("Pair one to use this {} as its touchpad and keyboard.", mine), color = p.muted)
        }
        return
    }
    val name = pc.name
    val online = pc.isOnline
    var slides by rememberSaveable { mutableStateOf(false) }

    fun click(b: MouseButton) {
        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
        Wunoo.toComputer(Msg.PointerButton(b, true))
        Wunoo.toComputer(Msg.PointerButton(b, false))
    }

    val low = onItsSide
    val kinds = @Composable { at: Modifier ->
        for ((label, on) in listOf(say("Pointer") to !slides, say("Slides") to slides)) Pill(
            label, at, if (on) p.ink else p.surface, if (on) p.ground else p.ink,
        ) { slides = label == say("Slides") }
    }
    val computers = @Composable {
        if (s.computers.size > 1) for (c in s.computers) {
            val on = c.id == pc.id
            Pill(c.name, fill = if (on) p.idle else p.surface, ink = if (on) p.onIdle else p.ink, enabled = c.isOnline) { Wunoo.select(c.id) }
        }
    }
    Column(modifier.fillMaxSize().padding(horizontal = 12.dp), Arrangement.spacedBy(8.dp)) {
        // On its side all of that is in one line, as the height is for the fingers. In a wide window it would be far apart.
        if (low || roomy) Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
            kinds(Modifier)
            if (s.computers.size > 1) Spacer(Modifier.width(12.dp))
            computers()
        } else {
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) { kinds(Modifier.weight(1f)) }
            if (s.computers.size > 1) Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) { computers() }
        }
        if (slides) return@Column Slides(name, online)
        Box(
            Modifier.weight(1f).fillMaxWidth().clip(RoundedCornerShape(28.dp)).background(p.idle).then(p.rim(p.edge, RoundedCornerShape(28.dp)))
                .pointerInput(online) { if (online) gestures(density, haptic::performHapticFeedback, ::click) },
        ) {
            Column(Modifier.align(Alignment.BottomStart).padding(20.dp)) {
                Txt(if (online) say("Move the pointer on {}", name) else say("{} is out of reach", name), style = Type.title, color = p.onIdle)
                if (!low || !largeLetters) Txt(say("Tap to click, two fingers to right-click or scroll. Hold, then move, to drag."), color = p.onIdle)
            }
        }
        val typing = @Composable { modifier: Modifier ->
            Typing(
                say("Type on the computer"), modifier, online, { Wunoo.toComputer(Msg.TypeText(it)) },
                { Wunoo.toComputer(Msg.KeyPress(SpecialKey.BACKSPACE)) }, { Wunoo.toComputer(Msg.KeyPress(SpecialKey.ENTER)) },
            )
        }
        val large = largeLetters && !low
        // Large letters have a line of their own.
        if (large) typing(Modifier.fillMaxWidth())
        Row(Modifier.fillMaxWidth().padding(bottom = 4.dp), Arrangement.spacedBy(8.dp)) {
            val key = if (large) Modifier.weight(1f) else Modifier
            if (!large) typing(Modifier.weight(1f))
            Pill("Esc", key, enabled = online) { Wunoo.toComputer(Msg.KeyPress(SpecialKey.ESCAPE)) }
            Pill("Tab", key, enabled = online) { Wunoo.toComputer(Msg.KeyPress(SpecialKey.TAB)) }
        }
    }
}

/** A remote for a slide show. The volume keys turn the page too, without looking. */
@Composable
private fun ColumnScope.Slides(name: String, online: Boolean) {
    val p = palette
    val view = LocalView.current
    val haptic = LocalHapticFeedback.current
    var since by rememberSaveable { mutableStateOf<Long?>(null) }
    var seconds by remember { mutableLongStateOf(0) }
    fun turn(k: SpecialKey) {
        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
        if (since == null) since = SystemClock.elapsedRealtime()
        Wunoo.toComputer(Msg.KeyPress(k))
    }
    DisposableEffect(online) {
        view.keepScreenOn = true
        if (online) MainActivity.volumeKeys = { up -> turn(if (up) SpecialKey.LEFT else SpecialKey.RIGHT) }
        onDispose {
            view.keepScreenOn = false
            MainActivity.volumeKeys = null
        }
    }
    LaunchedEffect(since) {
        while (true) {
            seconds = since?.let { (SystemClock.elapsedRealtime() - it) / 1000 } ?: 0
            delay(500)
        }
    }
    val hints = !onItsSide || !largeLetters
    val next = @Composable { at: Modifier -> Column(
        at.clip(RoundedCornerShape(28.dp)).background(p.idle).then(p.rim(p.edge, RoundedCornerShape(28.dp)))
            .clickable(online, say("Next slide"), Role.Button) { turn(SpecialKey.RIGHT) }.padding(20.dp),
    ) {
        Txt(time(seconds * 1000), style = Type.display, color = p.onIdle)
        Spacer(Modifier.weight(1f))
        Txt(if (online) say("Next slide") else say("{} is out of reach", name), style = Type.title, color = p.onIdle)
        if (hints) Txt(say("Tap anywhere here, or press volume down."), color = p.onIdle)
    } }
    val before = @Composable { at: Modifier -> Column(
        at.clip(RoundedCornerShape(28.dp)).background(p.surface).then(p.rim(p.edge, RoundedCornerShape(28.dp)))
            .clickable(online, say("Slide before"), Role.Button) { turn(SpecialKey.LEFT) }.padding(20.dp),
        Arrangement.Bottom,
    ) {
        Txt(say("Slide before"), style = Type.title)
        if (hints) Txt(say("Or volume up."), color = p.muted)
    } }
    // As one turns the pages of a book, where there is room beside it.
    if (onItsSide) Row(Modifier.weight(1f).fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
        before(Modifier.weight(1f).fillMaxHeight())
        next(Modifier.weight(2f).fillMaxHeight())
    } else {
        next(Modifier.weight(3f).fillMaxWidth())
        before(Modifier.weight(1f).fillMaxWidth())
    }
    Row(Modifier.fillMaxWidth().padding(bottom = 4.dp), Arrangement.spacedBy(8.dp)) {
        Pill(say("Start the show"), Modifier.weight(1f), p.here, p.onHere, enabled = online) {
            since = SystemClock.elapsedRealtime()
            Wunoo.toComputer(Msg.KeyPress(SpecialKey.F5))
        }
        Pill(say("End"), Modifier.weight(1f), enabled = online) {
            since = null
            Wunoo.toComputer(Msg.KeyPress(SpecialKey.ESCAPE))
        }
    }
}

private const val TAP_MS = 220
private const val HOLD_MS = 320

private suspend fun androidx.compose.ui.input.pointer.PointerInputScope.gestures(
    density: Float,
    buzz: (HapticFeedbackType) -> Unit,
    click: (MouseButton) -> Unit,
) = awaitEachGesture {
    val first = awaitFirstDown()
    val start = first.uptimeMillis
    var fingers = 1
    var travel = 0f
    var dragging = false
    while (true) {
        val e = awaitPointerEvent()
        val down = e.changes.filter { it.pressed }
        fingers = maxOf(fingers, down.size)
        val time = e.changes.first().uptimeMillis - start
        if (down.isEmpty() || e.changes.all { it.changedToUp() }) {
            when {
                dragging -> Wunoo.toComputer(Msg.PointerButton(MouseButton.LEFT, false))
                time < TAP_MS && travel < 12 * density ->
                    click(if (fingers >= 2) MouseButton.RIGHT else MouseButton.LEFT)
            }
            break
        }
        val sum = down.fold(Offset.Zero) { a, c -> a + c.positionChange() } / down.size.toFloat() / density
        if (sum == Offset.Zero) continue
        if (!dragging && fingers == 1 && travel < 6 * density && time > HOLD_MS) {
            dragging = true
            buzz(HapticFeedbackType.LongPress)
            Wunoo.toComputer(Msg.PointerButton(MouseButton.LEFT, true))
        }
        travel += hypot(sum.x, sum.y) * density
        if (fingers >= 2) {
            Wunoo.toComputer(Msg.Scroll(sum.x * 1.6f, sum.y * 1.6f))
        } else {
            // Slow movements are precise, fast ones cross the screen.
            val speed = hypot(sum.x, sum.y)
            val gain = (1.1f + speed * .12f).coerceAtMost(3.2f)
            Wunoo.toComputer(Msg.PointerMove(sum.x * gain, sum.y * gain))
        }
        e.changes.forEach { it.consume() }
    }
}

/**
 * Says each edit as it is typed: new letters, or that the last one goes. The field keeps a guard
 * character so that backspace is noticed even when nothing was typed here.
 */
@Composable
fun Typing(hint: String, modifier: Modifier, enabled: Boolean, write: (String) -> Unit, back: () -> Unit, enter: () -> Unit) {
    val p = palette
    val guard = "\u200B"
    val empty = TextFieldValue(guard, TextRange(1))
    var value by remember { mutableStateOf(empty) }
    BasicTextField(
        value = value,
        onValueChange = { new ->
            val old = value.text
            val same = old.commonPrefixWith(new.text).length
            repeat(old.length - same) { back() }
            val added = new.text.substring(same).replace(guard, "")
            if (added.isNotEmpty()) write(added)
            value = if (new.text.isEmpty() || new.text.length > 200) empty else new
        },
        enabled = enabled,
        modifier = modifier,
        textStyle = Type.body.copy(color = p.ink),
        singleLine = true,
        cursorBrush = SolidColor(p.here),
        // Suggestions would rewrite words that are already on the computer.
        keyboardOptions = KeyboardOptions(
            autoCorrectEnabled = false, keyboardType = KeyboardType.Text, imeAction = ImeAction.Send,
        ),
        keyboardActions = KeyboardActions(onSend = {
            enter()
            value = empty
        }),
        decorationBox = { field ->
            Box(
                Modifier.clip(RoundedCornerShape(24.dp)).background(p.surface).then(p.rim(p.edge, RoundedCornerShape(24.dp))).padding(horizontal = 18.dp, vertical = 13.dp),
                Alignment.CenterStart,
            ) {
                if (value.text == guard) Txt(hint, color = p.muted, fits = true, one = true)
                field()
            }
        },
    )
}
