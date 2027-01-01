package app.wunoo.ui

import app.wunoo.say
import android.graphics.BitmapFactory
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.wunoo.Parcel
import app.wunoo.R
import app.wunoo.Wunoo
import app.wunoo.WunooState
import app.wunoo.Files
import app.wunoo.device.Along
import app.wunoo.device.Screens
import uniffi.wunoo.Around
import uniffi.wunoo.Can
import uniffi.wunoo.Does
import uniffi.wunoo.MediaAction
import uniffi.wunoo.Msg
import uniffi.wunoo.Near
import uniffi.wunoo.Player
import uniffi.wunoo.Plays
import uniffi.wunoo.Wish
import uniffi.wunoo.wishes

private fun around(s: WunooState, pages: List<Can>): Around {
    fun plays(on: String, p: Player) = Plays(on, p.id, p.title, p.artist, p.app, p.playing)
    return Around(
        devices = s.online.map { d ->
            Near(d.id, d.name, d.camera, s.abilities[d.id].orEmpty().map { Can(it.id, it.name, it.sign, it.sure) })
        },
        plays = s.online.mapNotNull { d -> s.best(d.id)?.let { plays(d.id, it) } } + s.here.take(1).map { plays("", it) },
        // A phone has those itself.
        people = emptyList(), chats = emptyList(), phone = null, inCall = false, addsMonitors = false,
        along = Along.state(s),
        pages = pages,
    )
}

private fun iconOf(sign: String) = when (sign) {
    "play" -> R.drawable.ic_play
    "pause" -> R.drawable.ic_pause
    "next" -> R.drawable.ic_next
    "everywhere" -> R.drawable.ic_everywhere
    "bell" -> R.drawable.ic_bell
    "see" -> R.drawable.ic_see
    "camera" -> R.drawable.ic_camera
    "show" -> R.drawable.ic_show
    "up" -> R.drawable.ic_up
    "files" -> R.drawable.ic_files
    "text" -> R.drawable.ic_clip
    "web" -> R.drawable.ic_opens
    "lock" -> R.drawable.ic_lock
    "unlock" -> R.drawable.ic_unlock
    "sleep" -> R.drawable.ic_sleep
    "off" -> R.drawable.ic_off
    "light" -> R.drawable.ic_light
    "now" -> R.drawable.ic_now
    "touchpad" -> R.drawable.ic_devices
    "settings" -> R.drawable.ic_settings
    else -> R.drawable.ic_app
}

/** One field for everything: a few letters say what is wanted, on whichever device. [go] opens a page. */
@Composable
fun WishSheet(s: WunooState, open: Boolean, pages: List<Can>, begins: String = "", close: () -> Unit, go: (String) -> Unit) {
    var there by remember { mutableStateOf(open) }
    if (open) there = true
    val rise = remember { Animatable(1f) }
    LaunchedEffect(open) {
        rise.animateTo(if (open) 0f else 1f, tween(220))
        if (!open) there = false
    }
    val context = LocalContext.current
    val activity = LocalActivity.current
    // It outlives the sheet, which is gone by the time something is picked.
    var filesFor by rememberSaveable { mutableStateOf<String?>(null) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { Files.send(context, it, filesFor) }
    if (!there) return

    val p = palette
    var typed by remember { mutableStateOf(begins) }
    // It asked whether that is really meant.
    var asks by remember { mutableStateOf<Wish?>(null) }
    val found = remember(typed, s, pages) { wishes(typed, around(s, pages)) }
    val field = remember { FocusRequester() }
    LaunchedEffect(Unit) { field.requestFocus() }
    BackHandler(open) { close() }

    fun does(w: Wish) {
        if (!open) return
        if (w.sure && asks != w) {
            asks = w
            return
        }
        close()
        val on = w.on.ifEmpty { null }
        when (w.does) {
            Does.CONTINUE_THERE -> s.here.find { it.id == w.what }?.let { Wunoo.offer(Parcel.Playing(it, null), on) }
            Does.CONTINUE_HERE -> Wunoo.continueHere(w.what.substringBefore(' '), w.what.substringAfter(' '))
            Does.EVERYWHERE -> Along.play(context, null, w.what.isEmpty())
            Does.PLAY_PAUSE -> Wunoo.control(on, w.what, MediaAction.PlayPause)
            Does.NEXT -> Wunoo.control(on, w.what, MediaAction.Next)
            Does.RING -> if (!Wunoo.send(Msg.Ring(true), w.on)) Wunoo.toast(say("{} is not reachable right now", Wunoo.nameOf(w.on)))
            Does.DO -> s.abilities[w.on]?.find { it.id == w.what }?.let { a ->
                if (activity != null) Wunoo.act(activity, w.on, a) else if (!a.prove) Wunoo.act(w.on, a)
            }
            Does.SEE_SCREEN -> Screens.see(context, w.on)
            Does.SEE_CAMERA -> Screens.see(context, w.on, camera = true)
            Does.SHOW_SCREEN -> Wunoo.offer(Parcel.Screen, on)
            Does.SEND_FILES -> {
                filesFor = on
                pick.launch(arrayOf("*/*"))
            }
            Does.BROWSE, Does.FIND -> {
                if (w.on.isEmpty()) Wunoo.findEverywhere(w.what)
                else {
                    Wunoo.browse(w.on)
                    if (w.does == Does.FIND) Wunoo.findInFolder(w.what)
                }
                go("files")
            }
            Does.COPY -> Wunoo.offer(Parcel.Text(w.what), on)
            Does.OPEN -> Wunoo.sendLink(w.what, "", null, on)
            Does.GO -> go(w.what)
            // Only offered where there is a phone for it, or a desktop that adds monitors.
            Does.ADD_MONITOR, Does.CALL, Does.TEXT, Does.HANG_UP, Does.CHAT -> {}
        }
    }

    Box(
        Modifier.fillMaxSize().background(Color(0xFF12152A).copy(alpha = .55f * (1 - rise.value)))
            .then(if (open) Modifier.pointerInput(Unit) { detectTapGestures { close() } } else Modifier)
            .statusBarsPadding().navigationBarsPadding().imePadding().padding(12.dp),
        Alignment.TopCenter,
    ) {
        Column(
            Modifier.widthIn(max = 560.dp).fillMaxWidth()
                .graphicsLayer { translationY = -rise.value * 24.dp.toPx(); alpha = 1 - rise.value }
                .semantics { paneTitle = say("Just type") }
                .clip(RoundedCornerShape(28.dp)).background(p.ground).then(p.rim(p.edge, RoundedCornerShape(28.dp)))
                .pointerInput(Unit) { detectTapGestures { } }
                .padding(10.dp),
            Arrangement.spacedBy(6.dp),
        ) {
            Field(typed, say("What would you like to do?"), Modifier.fillMaxWidth().focusRequester(field), onDone = { found.firstOrNull()?.let(::does) }) {
                typed = it
                asks = null
            }
            Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
                if (found.isEmpty()) Txt(
                    say("Nothing fits. Try the name of a device, or what you want to do, such as “ring”."),
                    Modifier.padding(10.dp), color = p.muted,
                )
                for (w in found) Row(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(18.dp)).clickable(open, role = Role.Button) { does(w) }
                        .heightIn(min = 52.dp).padding(horizontal = 8.dp, vertical = 6.dp),
                    Arrangement.spacedBy(12.dp),
                    Alignment.CenterVertically,
                ) {
                    val here = w.on.isEmpty()
                    Box(Modifier.size(36.dp).clip(RoundedCornerShape(12.dp)).background(if (here) p.here else p.there), Alignment.Center) {
                        val picture = s.abilities[w.on]?.find { w.does == Does.DO && it.id == w.what }?.picture
                        val look = remember(picture) { picture?.takeIf { it.isNotEmpty() }?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }?.asImageBitmap() }
                        if (look != null) Image(look, null, Modifier.size(24.dp))
                        else Icon(painterResource(iconOf(w.sign)), null, Modifier.size(20.dp), if (here) p.onHere else p.onThere)
                    }
                    Txt(w.title, Modifier.weight(1f), Type.strong, lines = 2)
                    if (asks == w) Txt(say("Tap again"), style = Type.strong, color = p.danger)
                }
            }
        }
    }
}
