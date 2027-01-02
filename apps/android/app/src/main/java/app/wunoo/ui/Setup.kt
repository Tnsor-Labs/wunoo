package app.wunoo.ui

import app.wunoo.say
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.runtime.key
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.painterResource
import uniffi.wunoo.Peer
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.compose.ui.unit.Dp
import androidx.compose.foundation.layout.aspectRatio
import android.Manifest.permission
import android.annotation.SuppressLint
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.wunoo.HandsActivity
import app.wunoo.PhoneListener
import app.wunoo.R
import app.wunoo.Tiles
import app.wunoo.Wunoo
import app.wunoo.WunooState
import app.wunoo.mine
import com.google.zxing.BarcodeFormat
import com.journeyapps.barcodescanner.BarcodeView
import com.journeyapps.barcodescanner.DefaultDecoderFactory
import app.wunoo.HomeWidget
import app.wunoo.device.Autostart
import app.wunoo.device.Stopped
import app.wunoo.device.Folders
import app.wunoo.device.Hands
import app.wunoo.device.Near
import app.wunoo.device.Keep
import app.wunoo.device.Photos
import app.wunoo.device.Visits
import app.wunoo.isOnline
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.wunoo.PeerStatus

/** Pairing: scan, pick a nearby device, or type an address. */
@Composable
fun PairScreen(
    s: WunooState, modifier: Modifier = Modifier,
    /** Instead of the real code, for pictures of this page. */
    made: String? = null,
    shown: Boolean = false,
    onCancel: (() -> Unit)?,
) {
    val p = palette
    val context = LocalContext.current
    val code = s.code
    if (code != null) {
        Column(modifier.fillMaxSize().padding(24.dp), Arrangement.spacedBy(16.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
            Txt(say("Does {} show the same number?", code.name), style = Type.title.copy(textAlign = TextAlign.Center))
            Txt(code.code, style = Type.display.copy(fontSize = 56.sp, lineHeight = 64.sp, letterSpacing = 6.sp))
            if (code.waiting) Txt(say("Now confirm on {}.", code.name), color = p.muted)
            else {
                Pill(say("They match"), Modifier.widthIn(max = 420.dp).fillMaxWidth(), p.here, p.onHere) { Wunoo.confirmCode(true) }
                Pill(say("They don't"), Modifier.widthIn(max = 420.dp).fillMaxWidth(), p.surface) { Wunoo.confirmCode(false) }
            }
        }
        return
    }
    var giving by remember { mutableStateOf(false) }
    if (giving) return GiveScreen(modifier) { giving = false }
    var scanning by remember { mutableStateOf(false) }
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { scanning = it }
    // Stays when the window gets another size, and the page another shape.
    var address by rememberSaveable { mutableStateOf("") }
    var typing by rememberSaveable { mutableStateOf(false) }
    // There is no other device yet, and maybe nobody knows what this is.
    val first = onCancel == null
    // Two phones need no computer for it: one shows a code, and the other one scans it.
    var showing by rememberSaveable { mutableStateOf(shown) }
    val roomy = roomy
    val look = {
        showing = false
        val granted = ContextCompat.checkSelfPermission(context, permission.CAMERA) == PackageManager.PERMISSION_GRANTED
        if (granted) scanning = true else camera.launch(permission.CAMERA)
    }
    val show = @Composable {
        val link = made ?: ownLink()
        val at = Modifier.widthIn(max = 300.dp).fillMaxWidth()
        if (link != null) Code(link, at) else Spacer(at.aspectRatio(1f))
    }
    val scan = @Composable { high: Dp ->
        if (showing && !roomy) {
            Txt(say("Open Wunoo on the other device, choose “Scan the code” and point it at this one. It joins all the devices you already have."), color = p.muted)
            Box(Modifier.fillMaxWidth(), Alignment.Center) { show() }
            Pill(if (s.pairing) say("Connecting") else say("Scan the code"), Modifier.fillMaxWidth(), p.surface, enabled = !s.pairing, onClick = look)
        } else {
            Txt(say("On a computer, Wunoo shows a code: point this {} at it. Another phone appears here once Wunoo is open on both.", mine), color = p.muted)
            // With large letters the buttons need more than that.
            Box(Modifier.fillMaxWidth().then(if (scanning) Modifier.height(high) else Modifier.heightIn(min = high)).clip(RoundedCornerShape(28.dp)).background(p.here), Alignment.Center) {
                if (scanning && !s.pairing) Scanner(Modifier.fillMaxSize()) {
                    scanning = false
                    Wunoo.pairWithLink(it)
                }
                else Column(Modifier.padding(16.dp), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
                    Pill(if (s.pairing) say("Connecting") else say("Scan the code"), fill = p.there, ink = p.onThere, enabled = !s.pairing, onClick = look)
                    if (!roomy && !s.pairing) Pill(say("Show my code"), fill = p.surface) { showing = true }
                }
            }
        }
        s.pairError?.let { Txt(it, color = p.danger) }
    }
    // The quickest way, so it comes before the code. The others are yellow, here as everywhere.
    val near = @Composable {
        if (s.nearby.isNotEmpty()) Txt(say("On this network"), style = Type.title)
        for (d in s.nearby) Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(24.dp)).background(p.there).then(p.rim(p.onThere, RoundedCornerShape(24.dp))).padding(start = 18.dp, top = 10.dp, end = 10.dp, bottom = 10.dp),
            Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
        ) {
            Icon(painterResource(kindIcon(d.kind)), null, Modifier.size(24.dp), p.onThere)
            Txt(d.name, Modifier.weight(1f), Type.strong, p.onThere, lines = 2)
            Pill(say("Pair"), fill = p.onThere, ink = p.there, enabled = !s.pairing) { Wunoo.pairNearby(d.id) }
        }
    }
    val rest = @Composable {
        if (ownApp(context) != null) Line(say("No Wunoo there yet?"), say("Give it to an Android phone beside you, without a store and without mobile data.")) {
            Pill(say("Give"), fill = p.surface, icon = R.drawable.ic_send) { giving = true }
        }
        if (!typing) Pill(say("Enter an address"), Modifier.padding(bottom = 24.dp), p.surface, icon = R.drawable.ic_keys) { typing = true }
        else {
            Txt(say("No camera, or nothing found? Enter the other device's address or link."), color = p.muted)
            val connect = {
                if (address.trim().startsWith("wunoo:")) Wunoo.pairWithLink(address) else Wunoo.pairAddress(address)
            }
            Row(Modifier.padding(bottom = 24.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Field(address, "192.168.1.20", Modifier.weight(1f), connect) { address = it }
                Pill(say("Connect"), fill = p.surface, enabled = address.isNotBlank() && !s.pairing, onClick = connect)
            }
        }
        if (onCancel != null) Pill(say("Cancel"), Modifier.fillMaxWidth().padding(bottom = 24.dp), p.surface, onClick = onCancel)
    }
    Column(
        modifier.fillMaxSize().verticalScroll(rememberScrollState()).wrapContentWidth().widthIn(max = 1040.dp).padding(horizontal = 20.dp),
        Arrangement.spacedBy(14.dp, if (roomy) Alignment.CenterVertically else Alignment.Top),
    ) {
        Txt(if (s.pairing) say("Pairing…") else if (first) say("All your devices, together as one") else say("Pair a device"), Modifier.padding(top = 12.dp), Type.display)
        // With large letters it would push away what there is to press, and a code needs the room as well.
        if (first && !largeLetters && !showing) Txt(say("Go on with a video, answer a message, take a call or send a file on whichever of them is in front of you. They talk to each other directly, without a cloud."), Modifier.widthIn(max = 640.dp), color = p.muted)
        // Such a screen is seldom held up to another one. It is rather the one that shows a code, as a computer does.
        if (roomy) Row(Modifier.fillMaxWidth().padding(top = 6.dp), Arrangement.spacedBy(40.dp)) {
            Column(
                Modifier.weight(1f).clip(RoundedCornerShape(28.dp)).background(p.surface).then(p.rim(p.edge, RoundedCornerShape(28.dp))).padding(28.dp),
                Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally,
            ) {
                show()
                Txt(say("Scan with your phone"), Modifier.fillMaxWidth().padding(top = 8.dp), Type.title)
                Txt(say("Open Wunoo on the phone and point it at this code. It joins all the devices you already have."), Modifier.fillMaxWidth(), color = p.muted)
            }
            Column(Modifier.weight(1f), Arrangement.spacedBy(14.dp)) {
                near()
                scan(200.dp)
                rest()
            }
        } else {
            near()
            // One sees more in a large picture of the camera. Until then there is room for the rest.
            scan(if (scanning) 300.dp else 180.dp)
            rest()
        }
    }
}

/** What another device scans to be paired with this one. It is good for ten minutes, and only while it is seen. */
@Composable
private fun ownLink(): String? {
    var link by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    LifecycleStartEffect(Unit) {
        val shows = scope.launch {
            while (true) {
                link = Wunoo.pairLink()
                // Right after the start there is none yet.
                delay(if (link == null) 300 else 9 * 60_000L)
            }
        }
        onStopOrDispose {
            shows.cancel()
            link = null
            Wunoo.closePairLink()
        }
    }
    return link
}

@Composable
private fun Scanner(modifier: Modifier, onLink: (String) -> Unit) {
    val found by rememberUpdatedState(onLink)
    val context = LocalContext.current
    val view = remember {
        BarcodeView(context).apply {
            decoderFactory = DefaultDecoderFactory(listOf(BarcodeFormat.QR_CODE))
            decodeContinuous { r ->
                if (r.text.startsWith("wunoo:")) {
                    stopDecoding()
                    found(r.text)
                }
            }
        }
    }
    LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) { view.pause() }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { view.resume() }
    DisposableEffect(view) {
        view.resume()
        onDispose { view.pause() }
    }
    AndroidView({ view }, modifier)
}

@Composable
fun Field(value: String, hint: String, modifier: Modifier = Modifier, onDone: () -> Unit, onChange: (String) -> Unit) {
    val p = palette
    BasicTextField(
        value, onChange, modifier,
        textStyle = Type.body.copy(color = p.ink),
        singleLine = true,
        cursorBrush = SolidColor(p.here),
        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { onDone() }),
        decorationBox = { field ->
            Box(Modifier.clip(RoundedCornerShape(24.dp)).background(p.surface).then(p.rim(p.edge, RoundedCornerShape(24.dp))).padding(horizontal = 18.dp, vertical = 13.dp)) {
                if (value.isEmpty()) Txt(hint, color = p.muted, lines = 1)
                field()
            }
        },
    )
}

/** What other devices may do with this phone, each with what it is good for. */
private class Ability(
    val title: String,
    val why: String,
    val on: (Context) -> Boolean,
    val ask: Ask,
    /** Nice to have: offered in the settings, but nobody is reminded of it. */
    val extra: Boolean = false,
    /** For what one may want only at times. */
    val end: (() -> Unit)? = null,
    val exists: (Context) -> Boolean = { true },
)

private sealed interface Ask {
    class Permissions(vararg val names: String) : Ask
    class Screen(val intent: (Context) -> Intent) : Ask
    /** It is enough that somebody taps on it. */
    class Tap(val yes: () -> Unit) : Ask
}

private fun granted(c: Context, vararg p: String) =
    p.all { ContextCompat.checkSelfPermission(c, it) == PackageManager.PERMISSION_GRANTED }

@SuppressLint("BatteryLife", "InlinedApi") // Staying reachable is what the app is for.
private val abilities: List<Ability> = buildList {
    val calls = arrayOf(
        permission.READ_PHONE_STATE, permission.READ_CALL_LOG, permission.ANSWER_PHONE_CALLS, permission.CALL_PHONE,
    )
    add(
        Ability(say("Messages, notifications and media"), say("Read and answer messages on your other devices, and move what you play."),
            { PhoneListener.enabled(it) },
            Ask.Screen { c ->
                Intent(Settings.ACTION_NOTIFICATION_LISTENER_DETAIL_SETTINGS).putExtra(
                    Settings.EXTRA_NOTIFICATION_LISTENER_COMPONENT_NAME,
                    ComponentName(c, PhoneListener::class.java).flattenToString(),
                )
            }),
    )
    add(
        Ability(say("Open things right away"), say("Videos and links from other devices open without a tap."),
            { Settings.canDrawOverlays(it) },
            Ask.Screen { Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:${it.packageName}")) }),
    )
    add(Ability(say("Calls"), say("See who is calling, answer, hang up and dial from your other devices."), { granted(it, *calls) }, Ask.Permissions(*calls)))
    add(Ability(say("Contacts"), say("Names instead of numbers, and search when you dial."), { granted(it, permission.READ_CONTACTS) }, Ask.Permissions(permission.READ_CONTACTS)))
    add(Ability(say("Text messages"), say("Start a new text message from another device."), { granted(it, permission.SEND_SMS) }, Ask.Permissions(permission.SEND_SMS)))
    add(Ability(say("Photos"), say("See your latest photos and screenshots on your other devices, and open them there."), { Photos.allowed(it) }, Ask.Permissions(*Photos.permissions), extra = true))
    add(Ability(say("All files"), say("Look through this {}'s files on your other devices, and get them there.", mine), { Folders.allowed() }, Ask.Screen(Folders::askIntent), extra = true))
    add(
        Ability(say("Change files"), say("Save files on this {} from your other devices, rename and delete them. What is deleted goes to the bin here.", mine),
            { Wunoo.state.value.letsChange }, Ask.Tap { Wunoo.setLetsChange(true) }, extra = true,
            end = { Wunoo.setLetsChange(false) }, exists = { Folders.allowed() }),
    )
    add(
        Ability(say("Use this {} from other devices", mine), say("Touch and type on it from the device that sees its screen. Some banking apps do not open while this is on."),
            { Hands.on }, Ask.Screen { HandsActivity.intent(it, null) }, extra = true, end = { Hands.off() }),
    )
    if (Build.VERSION.SDK_INT >= 31) add(
        Ability(say("Near without Wi-Fi"), say("Goes on by Bluetooth where this {} shares no network with another device. The two have to be paired by Bluetooth, too.", mine),
            { Near.may(it) }, Ask.Permissions(permission.BLUETOOTH_CONNECT), exists = { Near.exists(it) }),
    )
    add(
        Ability(say("Reach them from anywhere"), say("Goes on through the internet when you are not at home, if a computer there has the same switch on. The two find each other in a public directory, and only they can read what it says there. Uses mobile data, and a little more of the battery."),
            { Wunoo.state.value.fromAnywhere }, Ask.Tap { Wunoo.setFromAnywhere(true) }, extra = true, end = { Wunoo.setFromAnywhere(false) }),
    )
    add(
        Ability(say("Stay connected"), say("Keeps the connection while the phone sleeps."),
            { it.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(it.packageName) },
            Ask.Screen { Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${it.packageName}")) }),
    )
    add(
        Ability(say("Autostart"), say("Without it, this {} stops Wunoo in the background.", mine), { Autostart.on(it) },
            Ask.Screen { Autostart.intent }, exists = { Autostart.exists(it) }),
    )
    add(
        Ability(say("Keep Wunoo running"), say("This {} has stopped Wunoo several times this week, and nobody reaches it then. Let it start by itself, or run in the background without limits.", mine),
            { false }, Ask.Screen { Stopped.way(it) }, exists = { Stopped.times(it) > 1 }),
    )
    if (Build.VERSION.SDK_INT >= 33) {
        add(Ability(say("Show alerts"), say("Tells you about arriving files and videos."), { granted(it, permission.POST_NOTIFICATIONS) }, Ask.Permissions(permission.POST_NOTIFICATIONS)))
    }
}

fun missingAbilities(c: Context) = abilities.count { !it.extra && it.exists(c) && !it.on(c) }

@Composable
fun SettingsScreen(s: WunooState, modifier: Modifier = Modifier, onPair: () -> Unit) {
    val p = palette
    val context = LocalContext.current
    // Most of these are changed in system screens; look again on the way back.
    var visit by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { visit++ }
    // What was wanted when Android had to ask first.
    var then by remember { mutableStateOf<(() -> Unit)?>(null) }
    val request = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        visit++
        Photos.permissionChanged(context)
        Near.open(context)
        then?.invoke()
        then = null
    }

    fun allow(a: Ability): Unit = when (val ask = a.ask) {
        is Ask.Permissions -> request.launch(arrayOf(*ask.names))
        is Ask.Tap -> ask.yes()
        is Ask.Screen -> runCatching { context.startActivity(ask.intent(context)) }
            .getOrElse { context.startActivity(Intent(Settings.ACTION_SETTINGS)) }
    }
    val all = abilities.filter { it.exists(context) }.map { it to remember(visit, s, it) { it.on(context) } }
    // First what does not work yet without a yes. The rest is there already, or up to whoever wants it.
    val (waiting, others) = all.partition { (a, on) -> !on && !a.extra }
    val waits = @Composable {
        if (waiting.isNotEmpty()) Column(
            Modifier.padding(top = 12.dp).fillMaxWidth().clip(RoundedCornerShape(28.dp)).background(p.surface).then(p.rim(p.edge, RoundedCornerShape(28.dp))).padding(horizontal = 20.dp, vertical = 16.dp),
            Arrangement.spacedBy(6.dp),
        ) {
            Txt(say("Waiting for your OK"), style = Type.title)
            for ((a, _) in waiting) Line(a.title, a.why) {
                val label = say("Allow")
                Pill(label, Modifier.semantics { contentDescription = "$label: ${a.title}" }, p.here, p.onHere) { allow(a) }
            }
        }
    }
    val allowed = @Composable {
        Txt(say("What your devices can do"), Modifier.padding(top = 12.dp, bottom = 4.dp), Type.title)
        for ((a, on) in others) {
            val end = a.end
            Line(a.title, a.why, if (on && end == null) Modifier.semantics(mergeDescendants = true) {} else Modifier) {
                if (on && end == null) Txt(say("On"), style = Type.strong, color = p.muted)
                else {
                    val label = if (on) say("Turn off") else say("Allow")
                    Pill(label, Modifier.semantics { contentDescription = "$label: ${a.title}" }, p.surface) {
                        if (on) {
                            end?.invoke()
                            // Android takes a moment for it.
                            scope.launch { delay(300); visit++ }
                        } else allow(a)
                    }
                }
            }
        }
        Choice(
            say("Paste what you copy elsewhere"),
            say("To send this {}'s clipboard, use Send clipboard in the control centre.", mine),
            s.syncClipboard, Wunoo::setSyncClipboard,
        )
        Choice(
            say("Show what comes in on your other devices"),
            say("Messages of another phone, to answer them here, and notifications of a computer while nobody is at it."),
            s.showNews, Wunoo::setShowNews,
        )
        Choice(
            say("Colors from the cover"),
            say("What plays gives its color to the card, instead of blue for this {} and yellow for other devices.", mine),
            s.coverColors, Wunoo::setCoverColors,
        )
        // Only where there is room for them, and wherever somebody has hidden them.
        if (roomy || !s.photosFirst) Choice(
            say("Photos on the first page"), say("The latest ones of your other phones stand there, below what plays."),
            s.photosFirst, Wunoo::setPhotosFirst,
        )
        val keepers by Keep.by.collectAsStateWithLifecycle()
        val could by Keep.could.collectAsStateWithLifecycle()
        for (d in s.paired) if (d.id in keepers || d.isOnline && d.id in could) Choice(
            say("Keep new photos on {}", d.name),
            say("Photos and videos you take from now on go to its Pictures folder by themselves."),
            d.id in keepers,
        ) { on ->
            if (!on) return@Choice Keep.wish(context, d.id, false)
            then = { if (Photos.allowed(context)) Keep.wish(context, d.id, true) }
            request.launch(Photos.more)
        }
        // Of those that have wanted to come.
        val guests by Visits.known.collectAsStateWithLifecycle()
        for (d in s.paired) guests[d.id]?.let { may ->
            Choice(
                say("Let the pointer of {} come here", d.name),
                say("Pushed over the edge of its screen, it goes on to this {}, with mouse and keyboard.", mine),
                may,
            ) { Visits.allow(context, d.id, it) }
        }

    }
    val elsewhere = @Composable {
        // Before Android 13, only the user could put them there.
        if (Build.VERSION.SDK_INT >= 33) {
            Txt(say("In the control centre"), Modifier.padding(top = 16.dp), Type.title)
            Txt(say("What plays on your other devices shows up there by itself. Add these for the rest."), style = Type.small, color = p.muted)
            FlowRow(Modifier.padding(vertical = 6.dp), Arrangement.spacedBy(8.dp), Arrangement.spacedBy(8.dp)) {
                for (t in Tiles.all) Pill(context.getString(t.label), fill = p.surface, icon = t.icon) { Tiles.add(context, t) }
            }
        }

        if (HomeWidget.canPin(context)) Line(say("On the home screen"), say("What plays on your devices, and the button that moves it.")) {
            Pill(say("Add"), fill = p.surface) { HomeWidget.pin(context) }
        }

    }
    val roomy = roomy
    val devices = @Composable {
        Txt(say("Devices"), Modifier.padding(top = if (roomy) 12.dp else 16.dp, bottom = 4.dp), Type.title)
        for (d in s.paired) key(d.id) { Known(d) }
        Pill(say("Pair another device"), Modifier.padding(vertical = 8.dp), p.surface, onClick = onPair)

        Txt(say("This {}'s name", mine), Modifier.padding(top = 16.dp, bottom = 4.dp), Type.title)
        var name by remember(s.name) { mutableStateOf(s.name) }
        Row(Modifier.padding(bottom = 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            Field(name, say("Name"), Modifier.weight(1f), { Wunoo.setName(name) }) { name = it }
            Pill(say("Save"), fill = p.surface, enabled = name.isNotBlank() && name != s.name) { Wunoo.setName(name) }
        }
    }

    val page = modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp)
    // Beside each other the devices are at the top, too.
    if (roomy) Row(page, Arrangement.spacedBy(48.dp)) {
        Column(Modifier.weight(1f).padding(bottom = 32.dp), Arrangement.spacedBy(6.dp)) {
            waits()
            allowed()
        }
        Column(Modifier.weight(1f), Arrangement.spacedBy(6.dp)) {
            devices()
            elsewhere()
            Spacer(Modifier.height(32.dp))
        }
    } else Column(page.wrapContentWidth(Alignment.Start).widthIn(max = 640.dp).padding(bottom = 32.dp), Arrangement.spacedBy(6.dp)) {
        waits()
        devices()
        allowed()
        elsewhere()
    }
}

/** What it is and what it is good for. On small screens only the name has to share its line, so there is room for all of it. */
@Composable
private fun Line(
    title: String, what: String, modifier: Modifier = Modifier,
    /** With large letters a button goes below the words, or it would break the long ones. */
    beside: Boolean = !largeLetters,
    end: @Composable () -> Unit,
) = BoxWithConstraints(modifier.fillMaxWidth()) {
    val wide = maxWidth > 480.dp
    if (!beside && !wide) Column(Modifier.padding(vertical = 8.dp), Arrangement.spacedBy(2.dp)) {
        Txt(title, style = Type.strong)
        Txt(what, style = Type.small, color = palette.muted)
        Spacer(Modifier.height(4.dp))
        end()
    } else Column(Modifier.padding(vertical = 8.dp), Arrangement.spacedBy(2.dp)) {
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Txt(title, style = Type.strong)
                if (wide) Txt(what, style = Type.small, color = palette.muted)
            }
            end()
        }
        if (!wide) Txt(what, style = Type.small, color = palette.muted)
    }
}

/** Something to switch on or off, by touching any part of it. */
@Composable
private fun Choice(title: String, what: String, on: Boolean, set: (Boolean) -> Unit) {
    val p = palette
    val keys = remember { MutableInteractionSource() }
    Line(title, what, Modifier.toggleable(on, keys, null, role = Role.Switch, onValueChange = set), beside = true) {
        Switch(
            on, null, Modifier.indication(keys, Ringed()),
            // Only the one that is on is filled. In the dark a filled one that is off would shine more than one that is on.
            colors = SwitchDefaults.colors(
                checkedTrackColor = p.here, checkedThumbColor = p.onHere, uncheckedTrackColor = Color.Transparent, uncheckedBorderColor = p.edge, uncheckedThumbColor = p.edge,
            ),
        )
    }
}

/** One of the other devices. It opens like a card, and in it one parts with it. */
@Composable
private fun Known(d: Peer) {
    val p = palette
    var opens by remember { mutableStateOf(false) }
    var sure by remember { mutableStateOf(false) }
    val tray by animateFloatAsState(if (opens) 1f else 0f, tween(220), label = "tray")
    val shape = RoundedCornerShape(24.dp)
    Column(Modifier.fillMaxWidth().clip(shape).background(p.surface).then(p.rim(p.edge, shape)).animateContentSize(tween(220)).padding(12.dp)) {
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            Row(
                Modifier.weight(1f).clip(RoundedCornerShape(14.dp)).clickable(onClickLabel = say("More for {}", d.name), role = Role.Button) {
                    opens = !opens
                    sure = false
                }.heightIn(min = 48.dp),
                Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
            ) {
                // With large letters the name needs the room.
                if (!largeLetters) Box(Modifier.size(44.dp).clip(RoundedCornerShape(14.dp)).background(p.raised), Alignment.Center) {
                    Icon(painterResource(kindIcon(d.kind)), null, Modifier.size(24.dp), if (d.isOnline) p.ink else p.muted)
                }
                Column(Modifier.weight(1f, false)) {
                    Txt(d.name, style = Type.strong, lines = 1)
                    Txt(if (d.bluetooth) say("Connected by Bluetooth") else if (d.outside) say("Connected through the internet") else if (d.status == PeerStatus.CONNECTED) say("Connected") else say("Out of reach"), style = Type.small, color = p.muted)
                }
                Icon(painterResource(R.drawable.ic_opens), null, Modifier.size(20.dp).graphicsLayer { rotationZ = 180 * tray }, p.ink)
            }
            if (d.status == PeerStatus.CONNECTED) {
                val whom = say("Ring {}", d.name)
                val rings = { Wunoo.send(uniffi.wunoo.Msg.Ring(true), d.id) }
                // A bell is understood without words, and in some languages they are long.
                if (largeLetters || !roomy) Round(R.drawable.ic_bell, whom, p.ink, solid = p.raised) { rings() }
                else Pill(say("Ring"), Modifier.semantics { contentDescription = whom }, icon = R.drawable.ic_bell) { rings() }
            }
        }
        if (opens) Pill(if (sure) say("From all your devices?") else say("Remove"), Modifier.padding(top = 8.dp), ink = p.danger) {
            if (sure) Wunoo.unpair(d.id) else sure = true
        }
    }
}
