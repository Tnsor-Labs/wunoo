package app.wunoo.ui

import app.wunoo.say
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.foundation.layout.widthIn
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.wunoo.Parcel
import app.wunoo.R
import app.wunoo.Wunoo
import app.wunoo.WunooState
import app.wunoo.isOnline
import uniffi.wunoo.DeviceKind
import uniffi.wunoo.Peer

fun kindIcon(k: DeviceKind) = when (k) {
    DeviceKind.PHONE -> R.drawable.ic_phone
    DeviceKind.TABLET -> R.drawable.ic_tablet
    DeviceKind.LAPTOP -> R.drawable.ic_laptop
    DeviceKind.DESKTOP -> R.drawable.ic_desktop
}

fun Peer.status() = when {
    !isOnline -> say("Out of reach")
    battery != null -> if (charging) say("{}% charging", battery) else "$battery%"
    else -> ""
}

private fun question(p: Parcel) = when (p) {
    is Parcel.Files -> p.files.singleOrNull()?.let { say("Send {} to", it.name) } ?: say("Send {} files to", p.files.size)
    is Parcel.Link -> if (p.item.title.isEmpty()) say("Open the link on") else say("Continue {} on", p.item.title)
    is Parcel.Playing -> if (p.player.title.isEmpty()) say("Continue on") else say("Continue {} on", p.player.title)
    is Parcel.Text -> say("Send the text to")
    Parcel.Screen -> say("Show this screen on")
}

/** "Send to". The devices look the way they do everywhere else. [keys] is where a keyboard goes first. */
@Composable
fun SendSheet(s: WunooState, keys: FocusRequester = remember { FocusRequester() }) {
    // Still to be seen while it leaves.
    var last by remember { mutableStateOf(s.sending) }
    if (s.sending != null) last = s.sending
    val open = s.sending != null
    val rise = remember { Animatable(1f) }
    LaunchedEffect(open) {
        rise.animateTo(if (open) 0f else 1f, tween(220))
        if (!open) last = null
    }
    // Nobody has to say any more where something goes on that has ended.
    val ended = (s.sending as? Parcel.Playing)?.let { w ->
        (if (w.from == null) s.here else s.there[w.from]?.players.orEmpty()).none { it.id == w.player.id }
    } == true
    LaunchedEffect(ended) { if (ended) Wunoo.keepIt() }
    val parcel = last ?: return
    val p = palette
    BackHandler(open) { Wunoo.keepIt() }
    // At the bottom, where the thumb is. In a wide window that is far away, and it lies in the middle.
    val wide = LocalConfiguration.current.run { screenWidthDp >= 600 && screenHeightDp >= 480 }
    val shape = if (wide) RoundedCornerShape(28.dp) else RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)
    Box(
        Modifier.fillMaxSize().background(Color(0xFF12152A).copy(alpha = .55f * (1 - rise.value)))
            .then(if (open) Modifier.pointerInput(Unit) { detectTapGestures { Wunoo.keepIt() } } else Modifier),
        if (wide) Alignment.Center else Alignment.BottomCenter,
    ) {
        Column(
            Modifier.statusBarsPadding().padding(top = 24.dp)
                .then(if (wide) Modifier.navigationBarsPadding().padding(bottom = 24.dp).widthIn(max = 520.dp) else Modifier).fillMaxWidth()
                .graphicsLayer {
                    translationY = rise.value * if (wide) 48.dp.toPx() else size.height
                    if (wide) alpha = 1 - rise.value
                }
                .semantics { paneTitle = question(parcel) }
                .focusRequester(keys).focusGroup()
                .clip(shape)
                .background(p.ground)
                .then(p.rim(p.edge, shape))
                .pointerInput(Unit) { detectTapGestures { } }
                .verticalScroll(rememberScrollState())
                .then(if (wide) Modifier else Modifier.navigationBarsPadding())
                .padding(16.dp),
            Arrangement.spacedBy(6.dp),
        ) {
            Txt(question(parcel), Modifier.padding(8.dp, 8.dp, 8.dp, 10.dp), Type.title, lines = 2)
            for (d in s.targets(parcel)) {
                val ink = if (d.isOnline) p.onIdle else p.ink
                Row(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(22.dp))
                        .background(if (d.isOnline) p.idle else p.surface)
                        .then(p.rim(p.edge, RoundedCornerShape(22.dp)))
                        .clickable(open, role = Role.Button) { Wunoo.chosen(d.id) }
                        .heightIn(min = 64.dp).padding(horizontal = 20.dp, vertical = 12.dp),
                    Arrangement.spacedBy(14.dp),
                    Alignment.CenterVertically,
                ) {
                    Icon(painterResource(kindIcon(d.kind)), null, Modifier.size(24.dp), ink)
                    Txt(d.name, Modifier.weight(1f), Type.strong, ink, 1)
                    Txt(if (d.isOnline) d.status() else say("When it is back"), style = Type.small, color = ink, lines = 1)
                }
            }
            Spacer(Modifier.height(2.dp))
            Pill(say("Cancel"), Modifier.fillMaxWidth(), p.surface) { Wunoo.keepIt() }
        }
    }
}
