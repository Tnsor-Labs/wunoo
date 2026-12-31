package app.wunoo.ui

import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.wunoo.Wunoo
import app.wunoo.mine
import app.wunoo.say
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import com.google.zxing.qrcode.encoder.Encoder
import kotlinx.coroutines.delay
import uniffi.wunoo.Taken

/** The app itself, if it is one file: what a store has put here in parts, nobody else could use. */
fun ownApp(c: Context): String? = c.applicationInfo.run { if (splitSourceDirs.isNullOrEmpty()) sourceDir else null }

/**
 * Gives Wunoo to a phone beside this one, that needs nothing for it but its camera and a browser. It can be had
 * for as long as this is seen.
 */
@Composable
fun GiveScreen(modifier: Modifier = Modifier, onDone: () -> Unit) {
    val context = LocalContext.current
    val giving = remember { ownApp(context)?.let(Wunoo::giveApp) }
    var links by remember { mutableStateOf(giving?.links().orEmpty()) }
    var taken by remember { mutableStateOf(giving?.taken()) }
    val view = LocalView.current
    DisposableEffect(giving) {
        // Nobody can read the code from a screen that is off.
        view.keepScreenOn = true
        onDispose {
            view.keepScreenOn = false
            giving?.stop()
            giving?.close()
        }
    }
    LaunchedEffect(giving) {
        while (giving != null) {
            delay(500)
            links = giving.links()
            taken = giving.taken()
        }
    }
    BackHandler(onBack = onDone)
    GivePage(links, taken, modifier, onDone)
}

@Composable
fun GivePage(links: List<String>, taken: Taken?, modifier: Modifier = Modifier, onDone: () -> Unit) {
    val p = palette
    // There can be two, such as a Wi-Fi and the hotspot of this phone.
    var which by remember { mutableIntStateOf(0) }
    val link = links.getOrNull(which % links.size.coerceAtLeast(1))
    // How far it is should be seen below it, on small screens too.
    val side = (LocalConfiguration.current.screenHeightDp * .36f).coerceIn(180f, 320f).dp
    Column(
        modifier.fillMaxSize().verticalScroll(rememberScrollState()).wrapContentWidth().widthIn(max = 560.dp).padding(horizontal = 20.dp),
        Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally,
    ) {
        Txt(say("Give Wunoo"), Modifier.fillMaxWidth().padding(top = 12.dp), Type.display)
        Txt(
            say("Scan this with the camera of an Android phone on the same Wi-Fi, or on the hotspot of this {}. It gets the app from here and uses no mobile data.", mine),
            Modifier.fillMaxWidth(), color = p.muted,
        )
        if (link == null) Txt(say("This {} is on no Wi-Fi now. Connect it, or turn on its hotspot.", mine), Modifier.fillMaxWidth().padding(vertical = 24.dp), Type.strong)
        else {
            Code(link, Modifier.widthIn(max = side).fillMaxWidth())
            Txt(link.removePrefix("http://"), style = Type.strong.copy(textAlign = TextAlign.Center))
        }
        if (taken != null) How(taken)
        if (links.size > 1) Pill(say("Try another way"), Modifier.fillMaxWidth(), p.surface) { which = (which + 1) % links.size }
        Pill(say("Done"), Modifier.fillMaxWidth().padding(bottom = 24.dp), p.here, p.onHere, onClick = onDone)
    }
}

/** How far the other phone is. */
@Composable
private fun How(t: Taken) {
    val p = palette
    val on = t.bytes > 0u && t.bytes < t.total
    val part = if (t.total > 0u) (t.bytes.toDouble() / t.total.toDouble()).toFloat() else 0f
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
        if (on) Box(Modifier.fillMaxWidth().height(8.dp).clip(RoundedCornerShape(4.dp)).background(p.surface)) {
            Box(Modifier.fillMaxWidth(part).fillMaxHeight().background(p.there))
        }
        Txt(
            when {
                on -> say("{}% is there", (part * 100).toInt().coerceAtMost(99))
                t.done > 0u -> say("It is there. Now it has to be opened on the other phone.")
                t.opened > 0u -> say("The other phone has found it.")
                else -> say("Waiting for the other phone")
            },
            style = Type.strong.copy(textAlign = TextAlign.Center),
        )
    }
}

/** Always dark on white, as many cameras read no other. */
@Composable
fun Code(text: String, modifier: Modifier) {
    val dots = remember(text) { Encoder.encode(text, ErrorCorrectionLevel.M).matrix }
    val what = say("The code for the other phone")
    Canvas(modifier.aspectRatio(1f).clip(RoundedCornerShape(28.dp)).background(Color.White).semantics { contentDescription = what }) {
        // Four free ones on each side belong to it.
        val one = size.width / (dots.width + 8)
        for (y in 0 until dots.height) for (x in 0 until dots.width) if (dots.get(x, y).toInt() == 1) {
            // A little larger, or fine lines are seen between them.
            drawRect(Color.Black, Offset((x + 4) * one, (y + 4) * one), Size(one + .5f, one + .5f))
        }
    }
}
