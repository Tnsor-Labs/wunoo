package app.wunoo.ui

import androidx.compose.foundation.border
import android.view.HapticFeedbackConstants
import app.wunoo.say
import android.app.Activity
import android.app.ActivityOptions
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.Bundle
import android.util.LruCache
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import app.wunoo.isTablet
import app.wunoo.mine
import kotlin.math.abs
import kotlin.math.min
import kotlin.math.roundToInt
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.runtime.movableContentOf
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.DisposableEffect
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitLongPressOrCancellation
import androidx.compose.foundation.gestures.awaitTouchSlopOrCancellation
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.toRect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.wunoo.CallActivity
import app.wunoo.Files
import app.wunoo.Parcel
import app.wunoo.R
import app.wunoo.ScreenService
import app.wunoo.Wunoo
import app.wunoo.WunooState
import app.wunoo.device.Along
import app.wunoo.device.Hands
import app.wunoo.device.Microphones
import app.wunoo.device.Media
import app.wunoo.device.Screens
import app.wunoo.device.Talks
import app.wunoo.isOnline
import kotlinx.coroutines.delay
import uniffi.wunoo.Ability
import uniffi.wunoo.DeviceKind
import uniffi.wunoo.MediaAction
import uniffi.wunoo.Msg
import uniffi.wunoo.Peer
import uniffi.wunoo.Player
import uniffi.wunoo.Signal
import uniffi.wunoo.cardColours
import uniffi.wunoo.tintOfCover

/**
 * Every device, this one at the bottom where the thumb is. Things move across the
 * seams between them. [onFiles] and [onAdd] open what is elsewhere in the app.
 */
@Composable
fun NowScreen(s: WunooState, modifier: Modifier = Modifier, onFiles: () -> Unit = {}, onAdd: () -> Unit = {}) {
    val context = LocalContext.current
    var filesFor by rememberSaveable { mutableStateOf<String?>(null) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) {
        Files.send(context, it, filesFor)
    }
    val others = s.paired
    val heard by Microphones.lent.collectAsStateWithLifecycle()
    val with by Along.with.collectAsStateWithLifecycle()
    val along by Along.others.collectAsStateWithLifecycle()
    val joined = along.filterValues { it.joined }.keys
    val several = others.size > 1
    val plays = others.filter { d -> d.isOnline && !s.there[d.id]?.players.isNullOrEmpty() }
    val busy = plays.size + if (s.here.isEmpty()) 0 else 1
    // Nothing else plays: it gets all the controls.
    val alone = busy <= 1

    @Composable
    fun Other(d: Peer, fills: Boolean, big: Boolean, roomy: Boolean = false) {
        val remote = s.there[d.id]
        val send = {
            filesFor = d.id
            pick.launch(arrayOf("*/*"))
        }
        // What there is to do instead, rather than nothing.
        val deeds = if (!roomy || several || !d.isOnline || d in plays) emptyList() else listOf(
            Deed(R.drawable.ic_up, say("Send files")) { send() },
            Deed(R.drawable.ic_files, say("Open its files")) {
                Wunoo.browse(d.id)
                onFiles()
            },
            Deed(R.drawable.ic_see, say("See its screen")) { Screens.see(context, d.id, from = it) },
            Deed(R.drawable.ic_bell, say("Make it ring")) { if (!Wunoo.send(Msg.Ring(true), d.id)) Wunoo.toast(say("{} is not reachable right now", d.name)) },
        )
        Slab(
            on = d.id,
            kind = d.kind,
            device = d.name,
            status = d.status(),
            signal = d.signal.takeIf { d.isOnline },
            near = d.bluetooth,
            away = d.outside,
            online = d.isOnline,
            player = remote?.players?.let { all -> all.find { it.playing } ?: all.firstOrNull() },
            readAt = remote?.at ?: 0,
            empty = when {
                several -> null
                d.isOnline -> say("Nothing playing there") to say("Start a video there and pick it up here.")
                else -> say("Waiting for {}", d.name) to say("It connects by itself when both devices are on the same network, or near each other and paired by Bluetooth.")
            },
            moveLabel = say("Continue here"),
            canMove = d.isOnline,
            volume = s.volumes[d.id],
            can = s.abilities[d.id].orEmpty(),
            compact = several && !(fills && alone) && !big,
            fills = fills,
            big = big,
            tinted = s.coverColors,
            deeds = deeds,
            onFiles = send.takeIf { deeds.isEmpty() },
            onScreen = if (d.isOnline && deeds.isEmpty()) ({ Screens.see(context, d.id, from = it) }) else null,
            onCamera = if (d.camera) ({ Screens.see(context, d.id, camera = true, from = it) }) else null,
            along = d.id in along,
            onAlong = if (d.along && d.isOnline && (s.here.isNotEmpty() || along.isNotEmpty())) ({ Along.play(context, d.id, d.id !in along) }) else null,
            onPass = if (s.online.size > 1) ({ p -> Wunoo.offer(Parcel.Playing(p, d.id)) }) else null,
        ) { Wunoo.continueHere(d.id, it.id) }
    }

    @Composable
    fun Here(fills: Boolean, big: Boolean, deeds: List<Deed>) = Slab(
        on = null,
        kind = null,
        device = say("This {}", mine),
        status = s.shownTo?.let {
            val name = Wunoo.nameOf(it)
            if (s.shownAway) say("Waiting for {} to come back", name) else if (Hands.on) say("{} sees this screen and can use it", name) else say("{} sees this screen", name)
        } ?: with?.let { say("Playing along with {}", Wunoo.nameOf(it.peer)) } ?: joined.singleOrNull()?.let { say("Also heard on {}", Wunoo.nameOf(it)) } ?: joined.size.takeIf { it > 1 }?.let { say("Also heard on {} devices", it) } ?: heard?.let { say("{} hears this microphone", Wunoo.nameOf(it.peer)) }.orEmpty(),
        online = true,
        player = s.here.firstOrNull(),
        readAt = Media.clock(),
        empty = say("Nothing playing here") to
            say("Whatever you play on this {} can move to {}.", mine, if (several) say("any of your devices") else others[0].name) + " " +
            say("You can also share a link or a file to Wunoo from any app."),
        moveLabel = if (s.online.size > 1) say("Continue on…") else say("Continue on {}", (s.online.firstOrNull() ?: others[0]).name),
        canMove = s.online.isNotEmpty(),
        compact = several && !(fills && alone) && !big,
        moving = s.moving != null,
        fills = fills,
        big = big,
        tinted = s.coverColors,
        shown = s.shownTo != null,
        deeds = deeds,
        onScreen = if ((s.online.isEmpty() || deeds.isNotEmpty()) && s.shownTo == null) null else ({
            if (s.shownTo != null) ScreenService.stop(context) else Wunoo.offer(Parcel.Screen)
        }),
        // It plays along itself, or others do with it.
        along = with != null || along.isNotEmpty(),
        onAlong = if (with != null) ({ Along.stop(context) }) else if (along.isEmpty() && (s.here.isEmpty() || Along.could(s).isEmpty())) null
        else ({ Along.play(context, null, along.isEmpty()) }),
    ) { Wunoo.continueThere(it.id) }

    // It stays the same card, wherever it is on the page, and grows from a line to all it has.
    val here by rememberUpdatedState<@Composable (Boolean, Boolean, Boolean) -> Unit> { fills, big, roomy ->
        Here(
            fills, big,
            if (!roomy || s.here.isNotEmpty()) emptyList() else listOfNotNull(
                Deed(R.drawable.ic_show, say("Show screen")) { Wunoo.offer(Parcel.Screen) }.takeIf { s.online.isNotEmpty() && s.shownTo == null },
                Deed(R.drawable.ic_devices, say("Add a device")) { onAdd() },
                Deed(R.drawable.ic_search, say("Find on all devices")) {
                    Wunoo.findEverywhere("")
                    onFiles()
                }.takeIf { s.online.isNotEmpty() },
                Deed(R.drawable.ic_clip, say("Send clipboard")) { Wunoo.sendClipboard(context) }.takeIf { s.online.isNotEmpty() },
            ),
        )
    }
    val card = remember { movableContentOf { fills: Boolean, big: Boolean, roomy: Boolean -> here(fills, big, roomy) } }

    // Room goes to what plays. With nothing on it, this phone needs but a line.
    val hereFills = busy == 0 || s.here.isNotEmpty()
    BoxWithConstraints(modifier.fillMaxSize().padding(horizontal = 12.dp)) {
        val big = busy == 1 && maxHeight >= (560 + 82 * others.size).dp * LocalDensity.current.fontScale
        // At the bottom, where the thumb is, unless the screen is too low to give up a line.
        val stays = maxHeight >= 420.dp && !largeLetters
        val tall = maxHeight
        // Room for both beside each other, as they are on a computer.
        if (maxWidth >= 560.dp) Column(Modifier.fillMaxSize().padding(bottom = 12.dp), Arrangement.spacedBy(6.dp)) {
            Calls(s)
            Row(Modifier.weight(1f), Arrangement.spacedBy(6.dp)) {
                val side = Modifier.weight(1f).clip(RoundedCornerShape(28.dp)).verticalScroll(rememberScrollState())
                Column(side) {
                    card(true, s.here.isNotEmpty() && tall >= 560.dp, tall >= 560.dp)
                    if (s.photosFirst && tall >= 560.dp) Shots(s)
                }
                Column(side, Arrangement.spacedBy(6.dp)) {
                    for (d in others) key(d.id) { Other(d, d in plays || !several, plays.size == 1 && tall >= (560 + 82 * (others.size - 1)).dp, tall >= 560.dp) }
                }
            }
        } else Column(Modifier.fillMaxSize(), Arrangement.spacedBy(6.dp)) {
            Calls(s)
            // Everything is as tall as what is in it, never more. What does not fit scrolls.
            Column(
                Modifier.weight(1f, fill = false).clip(RoundedCornerShape(28.dp)).verticalScroll(rememberScrollState()),
                Arrangement.spacedBy(6.dp),
            ) {
                for (d in others) key(d.id) { Other(d, d in plays || (busy == 0 && !several), big) }
                if (hereFills) card(true, big, false) else if (!stays) card(false, false, false)
            }
            if (!hereFills && stays) card(false, false, false)
        }
    }
}

/** Whoever is on a call, on whichever phone, and where it can go on. */
@Composable
private fun Calls(s: WunooState) {
    val c = LocalContext.current
    val calls by Talks.calls.collectAsStateWithLifecycle()
    val now by Talks.now.collectAsStateWithLifecycle()
    val ways by Talks.ways.collectAsStateWithLifecycle()
    for (call in calls.values) key(call.phone) {
        val here = now?.takeIf { it.phone == call.phone }?.on == true
        val on = Wunoo.nameOf(call.phone)
        val where = if (here) say("You are talking on this {}", mine) else if (call.rings) on else say("On a call on {}", call.at?.let(Wunoo::nameOf) ?: on)
        CallLine(here, if (call.rings) say("{} is calling", call.who) else call.who, where, { c.startActivity(CallActivity.intent(c, call.phone)) }) { ink, fill ->
            if (now?.phone != call.phone && remember(ways, s.peers) { Talks.way(call.phone) } != null)
                Pill(if (call.rings) say("Answer here") else say("Talk here"), Modifier, ink, fill) { c.startActivity(CallActivity.intent(c, call.phone, take = true)) }
        }
    }
    if (s.call == null) return
    val at = s.paired.find { it.id == (s.callAt ?: s.callSound) }
    val to = remember(s, ways) { Wunoo.talkers(s) }
    if (at == null && to.isEmpty()) return
    CallLine(at == null, s.call.ifEmpty { say("On a call") }, if (at == null) say("You are talking on this {}", mine) else say("You are talking on {}", at.name), null, under = if (to.size > 1) ({ ink, _ ->
        FlowRow(Modifier.padding(top = 12.dp), Arrangement.spacedBy(8.dp), Arrangement.spacedBy(8.dp)) {
            for (d in to) Pill(d.name, Modifier.widthIn(max = 220.dp), ink.copy(alpha = .16f), ink, kindIcon(d.kind)) { Wunoo.talkOn(d.id) }
        }
    }) else null) { ink, fill ->
        if (at != null) Pill(say("Talk here"), Modifier, ink, fill) { Wunoo.talkOn(null) }
        else to.singleOrNull()?.let { Pill(say("Talk on {}", it.name), Modifier.widthIn(max = 190.dp), ink, fill) { Wunoo.talkOn(it.id) } }
    }
}

@Composable
private fun CallLine(
    here: Boolean, who: String, where: String, open: (() -> Unit)?,
    under: (@Composable (Color, Color) -> Unit)? = null,
    does: @Composable (Color, Color) -> Unit,
) {
    val p = palette
    val fill by animateColorAsState(if (here) p.here else p.there, tween(300), label = "fill")
    val ink = if (here) p.onHere else p.onThere
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(28.dp)).background(fill).then(palette.rim(palette.edge, RoundedCornerShape(28.dp))).clickable(open != null) { open?.invoke() }.padding(16.dp, 12.dp)) {
        Row(Modifier, Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            Icon(painterResource(R.drawable.ic_call), null, Modifier.size(24.dp), ink)
            Column(Modifier.weight(1f)) {
                Txt(who, style = Type.strong, color = ink, lines = 1)
                Txt(where, style = Type.small, color = ink, lines = 2)
            }
            does(ink, fill)
        }
        under?.invoke(ink, fill)
    }
}

/** How well a phone hears its mobile network. */
@Composable
private fun Network(n: Signal, ink: Color) = Row(Modifier, Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
    Canvas(Modifier.size(15.dp, 11.dp).semantics { contentDescription = say("{} of 4 bars", n.bars) }) {
        val wide = size.width / 5.5f
        for (i in 0..3) {
            val tall = size.height * (.34f + .22f * i)
            drawRoundRect(
                if (i < n.bars.toInt()) ink else ink.copy(alpha = .28f), Offset(i * wide * 1.5f, size.height - tall), Size(wide, tall), CornerRadius(wide / 2.5f),
            )
        }
    }
    Txt(n.kind, style = Type.small, color = ink, one = true)
}

/** Something to do with a device. Told how a page can open out of its card. */
private class Deed(val icon: Int, val text: String, val does: (Bundle?) -> Unit)

/** One device: what it plays, and the button that moves it. [on] is null for this phone. */
@Composable
private fun Slab(
    on: String?,
    kind: DeviceKind?,
    device: String,
    status: String,
    /** The mobile network that it hears, if it says. */
    signal: Signal? = null,
    /** It is only there by Bluetooth. */
    near: Boolean = false,
    /** Only through the internet. */
    away: Boolean = false,
    online: Boolean,
    player: Player?,
    readAt: Long,
    empty: Pair<String, String>?,
    moveLabel: String,
    canMove: Boolean,
    compact: Boolean,
    /** With all it has to say; otherwise, when nothing plays, it is a line. */
    fills: Boolean,
    /** The only one that plays, with room for a picture. */
    big: Boolean,
    tinted: Boolean,
    moving: Boolean = false,
    /** How loud it is there, if it says. */
    volume: Int? = null,
    /** What there is to do while nothing plays, if there is room to say it in words. */
    deeds: List<Deed> = emptyList(),
    onFiles: (() -> Unit)? = null,
    /** What else can be done with it. */
    can: List<Ability> = emptyList(),
    /** Whether another device sees this screen. */
    shown: Boolean = false,
    /** To see the screen there, or show the one here. Told how a page can open out of this card. */
    onScreen: ((Bundle?) -> Unit)? = null,
    /** To see through the camera there, if it has one. */
    onCamera: ((Bundle?) -> Unit)? = null,
    /** What this phone plays is heard there at the same moment, or it could be. */
    along: Boolean = false,
    onAlong: (() -> Unit)? = null,
    onPass: ((Player) -> Unit)? = null,
    onMove: (Player) -> Unit,
) {
    val p = palette
    val there = on != null
    val plays = player != null && online
    // Colour means it is there. Out of reach, it has none.
    val picture = held(player?.art, plays)
    val art = rememberArt(picture)
    // Unless the user would rather have the colour of the cover.
    val tint = remember(art, tinted) { if (tinted && online) tintOf(picture) else null }
    val ink = if (tint != null) Color.White else if (!there) p.onHere else if (online) p.onIdle else p.ink
    val fill by animateColorAsState(tint?.card ?: if (!there) p.here else if (online) p.idle else p.surface, tween(300))
    val end by animateColorAsState(tint?.low ?: fill, tween(300))
    val name = Air.name(on)
    val air = LocalAir.current
    DisposableEffect(name) { onDispose { air.forget(name) } }
    SideEffect {
        air.arts[name] = art
        air.players[name] = player
        air.called[name] = device
    }
    // What was there is still seen while it goes.
    val kept = remember { arrayOfNulls<Shown>(1) }
    if (plays) kept[0] = Shown(player, art, big, compact)
    val has by animateFloatAsState(if (plays) 1f else 0f, if (plays) snap() else tween(200), label = "has")
    val stays by remember { derivedStateOf { has > 0f } }
    val shows = kept[0].takeIf { plays || stays }
    // Its cover is on the way to another device, or was, and is back.
    val flies = air.aloft.find { it.plays && it.from == name }
    // Or in somebody's hand.
    val lifted = air.held?.takeIf { it.from == name }
    val left = flies?.home == false || lifted?.home == false
    val gone by animateFloatAsState(if (left) 1f else 0f, if (flies?.home == true || lifted?.home == true) snap() else tween(if (left) 60 else 340), label = "gone")
    // Something came over and does not play yet.
    val guest = air.guests[name]
    // What was there matters less until then.
    val dim by animateFloatAsState(if (flies?.home == false || (guest != null && player?.playing != true)) .35f else 1f, tween(240), label = "dim")
    val begun = guest?.begun(player) == true
    LaunchedEffect(guest, begun) {
        if (guest == null) return@LaunchedEffect
        // It may never do so, and not say why.
        if (!begun) delay(9000)
        if (air.guests[name] === guest) air.guests.remove(name)
    }
    val landings = air.landings[name] ?: 0
    val seen = remember { landings }
    val glow = remember { Animatable(0f) }
    LaunchedEffect(landings) {
        if (landings == seen) return@LaunchedEffect
        glow.snapTo(1f)
        glow.animateTo(0f, tween(520))
    }
    // What begins to play comes out of the device. Not what was there already.
    val came = remember { arrayOfNulls<Air.Flight>(1) }
    if (begun) came[0] = guest
    val first = remember { booleanArrayOf(true) }
    val card = remember { arrayOfNulls<LayoutCoordinates>(1) }
    val icon = remember { Spot(card) }
    val front = remember { Spot(card) }
    val below = remember { Spot(card) }
    // Decided at once, or it would be seen in its place before it moves.
    val arrival = remember(plays, came[0]) { Animatable(if (plays && !first[0]) 1f else 0f).also { first[0] = false } }
    // The controls are there already if something else played before.
    val stay = remember(arrival) { front.known }
    // It swings a little beyond, and settles.
    LaunchedEffect(arrival) { arrival.animateTo(0f, spring(.78f, 260f)) }
    // When the card gets another form, its parts go from where they were to where they are.
    val glide = remember(shows?.big, shows?.compact) {
        front.leave()
        below.leave()
        Animatable(if (front.was.isEmpty) 0f else 1f)
    }
    LaunchedEffect(glide) { glide.animateTo(0f, tween(ROOM)) }
    // All else that can be done with a device is behind its name.
    var opens by remember { mutableStateOf(false) }
    val more = there && online
    val tray by animateFloatAsState(if (opens && more) 1f else 0f, tween(220), label = "tray")
    val holds by remember { derivedStateOf { tray > 0f } }
    // Said only if it takes a while: a word that comes and goes at once is but a flicker.
    var slow by remember { mutableStateOf(false) }
    LaunchedEffect(moving) {
        if (moving) delay(600)
        slow = moving
    }
    val moved = { if (below.was.isEmpty) 0f else (below.was.top - below.now.top) * glide.value }
    val words = Modifier.graphicsLayer {
        translationY = arrival.value * 24.dp.toPx() + moved()
        // They would be in the way of the cover until then.
        alpha = dim * (1f - arrival.value).coerceAtMost(1f) * (1f - 2.5f * glide.value).coerceIn(0f, 1f)
    }
    // It comes forward when it plays.
    val forward by animateFloatAsState(if (player?.playing != false) 1f else Air.BACK, tween(300), label = "forward")
    val cover = Modifier
        .onGloballyPositioned {
            air.covers[name] = it.place()
            front.at(it)
        }
        // Where it belongs, and comes back to.
        .drawBehind { if (lifted != null) drawRoundRect(ink, alpha = .1f, cornerRadius = CornerRadius(min(size.minDimension / 5, ROUND.toPx()))) }
        .then(if (shows != null && canMove) Modifier.carries(air, name, shows.player) else Modifier)
        .graphicsLayer {
            val comes = arrival.value != 0f
            val from = if (comes) icon.now else front.was
            if (from.isEmpty) return@graphicsLayer
            val far = if (comes) arrival.value else glide.value
            translationX = (from.left - front.now.left) * far
            // It drops out of the icon and then grows, as the name is right beside that.
            translationY = (from.top - front.now.top) * if (comes) far * abs(far) else far
        }
        // Its size and not a scale, so that wide pictures can come out of a square place.
        .layout { m, c ->
            val comes = arrival.value != 0f
            val from = if (comes) icon.now else front.was
            val far = if (from.isEmpty) 0f else if (comes) arrival.value else glide.value
            fun between(a: Int, b: Float) = lerp(a.toFloat(), b, far).roundToInt().coerceAtLeast(0)
            val whole = m.measure(Constraints.fixed(between(c.maxWidth, from.width), between(c.maxHeight, from.height)))
            layout(c.maxWidth, c.maxHeight) { whole.place(0, 0) }
        }
        // Not further out, where it is cut off at the edges of its place.
        .graphicsLayer {
            alpha = (1f - gone) * dim
            scaleX = forward
            scaleY = forward
        }
    val view = LocalView.current
    var edge by remember { mutableStateOf(Rect.Zero) }
    fun opening() = ActivityOptions.makeClipRevealAnimation(view, edge.left.toInt(), edge.top.toInt(), edge.width.toInt(), edge.height.toInt()).toBundle()
    Box {
        Column(
            Modifier.fillMaxWidth()
                .onGloballyPositioned {
                    card[0] = it
                    edge = it.place()
                    // Only what is to be seen of it, as the page scrolls.
                    if (online) air.cards[name] = it.boundsInRoot() else air.cards.remove(name)
                }
                .graphicsLayer { (1 + .015f * glow.value).let { scaleX = it; scaleY = it } }
                .clip(RoundedCornerShape(if (compact) 24.dp else 28.dp)).background(Brush.verticalGradient(listOf(fill, end)))
                .then(palette.rim(palette.edge, RoundedCornerShape(if (compact) 24.dp else 28.dp)))
                .drawBehind { if (glow.value > 0) drawRect(Color.White, alpha = .3f * glow.value) }
                // The card makes room for what is in it.
                .animateContentSize(tween(ROOM))
                .padding(20.dp, if (compact) 10.dp else 14.dp, 20.dp, if (!fills && player == null) (if (compact) 10.dp else 14.dp) else if (compact) 14.dp else 20.dp),
        ) {
            val press = remember { MutableInteractionSource() }
            val names = @Composable { modifier: Modifier ->
                Row(
                    modifier.heightIn(min = 48.dp).then(
                        if (more) Modifier.clickable(press, Ringed(12.dp), onClickLabel = say("More for {}", device), role = Role.Button) { opens = !opens } else Modifier,
                    ),
                    Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
                ) {
                    Box(
                        Modifier.size(24.dp).onGloballyPositioned {
                            air.homes[name] = it.place()
                            icon.at(it)
                        },
                        Alignment.Center,
                    ) {
                        if (guest != null && !begun) Guest(guest.art, ink)
                        else Icon(painterResource(kindIcon(kind ?: if (isTablet) DeviceKind.TABLET else DeviceKind.PHONE)), null, Modifier.size(24.dp), ink)
                    }
                    Column(Modifier.weight(1f, false).animateContentSize(tween(ROOM))) {
                        // Whoever needs large letters wants to read all of a long name.
                        Txt(device, style = Type.title, color = ink, lines = if (device.length > 14 && LocalDensity.current.fontScale > 1.15f) 2 else 1, fits = true)
                        val word = if (guest != null && !begun) if (there) say("Opening it there") else say("Opening it here")
                        else if (fills || !online) status else status.ifEmpty { say("Nothing playing") }
                        if (word.isNotEmpty() || near || away) Row(Modifier, Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                            if (word.isNotEmpty()) Txt(word, Modifier.weight(1f, false), Type.small, ink, 1)
                            if (signal != null && word == status) Network(signal, ink)
                            if (near) Icon(painterResource(R.drawable.ic_bluetooth), say("By Bluetooth"), Modifier.size(14.dp), ink)
                            if (away) Icon(painterResource(R.drawable.ic_globe), say("Through the internet"), Modifier.size(14.dp), ink)
                        }
                    }
                    if (more) Icon(painterResource(R.drawable.ic_opens), null, Modifier.size(20.dp).graphicsLayer { rotationZ = 180 * tray }, ink)
                }
            }
            val does = @Composable { modifier: Modifier ->
                Row(modifier) {
                    if (onAlong != null && !there) Round(
                        R.drawable.ic_everywhere, if (along) say("Play it only here") else say("Play it on all devices"),
                        if (along) fill else ink, solid = if (along) ink else null, onClick = onAlong,
                    )
                    if (onScreen != null) Round(
                        if (there) R.drawable.ic_see else if (shown) R.drawable.ic_close else R.drawable.ic_show,
                        if (there) say("See the screen of {}", device) else if (shown) say("Stop showing this screen") else say("Show this screen on another device"),
                        ink, onClick = { onScreen(opening()) },
                    )
                    if (onFiles != null) Round(R.drawable.ic_up, say("Send files to {}", device), ink, onClick = onFiles)
                }
            }
            // Below the name, and as far in as that. A single one has room beside it.
            if (largeLetters && listOfNotNull(onAlong.takeIf { !there }, onScreen, onFiles).size > 1) Column {
                names(Modifier.fillMaxWidth())
                does(Modifier.offset(x = 24.dp))
            } else Row(Modifier.heightIn(min = 48.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                names(Modifier.weight(1f))
                // The edge of the buttons reaches to the edge of the card.
                does(Modifier.offset(x = 8.dp))
            }
            if (on != null && (holds || (opens && more))) Tray(
                on, device, can, ink, fill, onCamera?.let { see -> { see(opening()) } }, along, onAlong,
                Modifier.fades(opens && more) { tray },
            )
            if (shows != null) DisposableEffect(Unit) {
                onDispose {
                    front.forget()
                    below.forget()
                }
            }
            if (shows != null) On(
                shows, on, device, readAt, volume, ink, fill, cover, words, Modifier.fades(plays) { if (plays) 1f else has },
                Modifier.onGloballyPositioned(below::at).graphicsLayer {
                    alpha = if (stay) 1f else (1f - arrival.value).coerceAtMost(1f)
                    translationY = moved()
                },
                Modifier.graphicsLayer { alpha = dim },
            ) {
                if (onPass != null) Pill(say("Send to…"), fill = ink.copy(alpha = .12f), ink = ink) { onPass(shows.player) }
                Pill(
                    if (slow) say("Moving it over") else moveLabel,
                    Modifier.weight(1f).then(Whole),
                    // Painted in the colour of where it goes.
                    fill = if (!there) p.toThere else if (tint != null) p.toHere else p.here,
                    ink = if (!there) p.onToThere else if (tint != null) p.onToHere else p.onHere,
                    enabled = canMove && !slow,
                ) { if (!moving) onMove(shows.player) }
            }
            if (!plays && empty != null && fills) Column(Modifier.graphicsLayer { alpha = (1f - 3 * has).coerceAtLeast(0f) }) {
                Spacer(Modifier.height(8.dp))
                Txt(empty.first, style = Type.title, color = ink)
                Spacer(Modifier.height(4.dp))
                // Two lines in any case, so that the tiles on the card beside it are as high up as these.
                Txt(empty.second, if (deeds.isEmpty()) Modifier else Modifier.heightIn(min = with(LocalDensity.current) { (Type.body.lineHeight * 2).toDp() }), color = ink)
                if (deeds.isNotEmpty()) Spacer(Modifier.height(10.dp))
                for (two in deeds.chunked(2)) Row(Modifier.padding(top = 6.dp).height(IntrinsicSize.Min), Arrangement.spacedBy(6.dp)) {
                    for (d in two) Column(
                        Modifier.weight(1f).fillMaxHeight().heightIn(min = 104.dp).clip(RoundedCornerShape(18.dp)).background(ink.copy(alpha = .1f))
                            .then(palette.rim(ink, RoundedCornerShape(18.dp)))
                            .clickable(role = Role.Button) { d.does(opening()) }
                            .semantics { contentDescription = if (there) d.text + ", " + device else d.text }
                            .padding(16.dp, 14.dp),
                        Arrangement.SpaceBetween,
                    ) {
                        Icon(painterResource(d.icon), null, Modifier.size(26.dp), ink)
                        Txt(d.text, Modifier.padding(top = 12.dp).clearAndSetSemantics { }, Type.strong, ink, 2)
                    }
                }
            }
        }
        val h = air.held
        if (h != null && !h.given && !h.turns && h.from != name && online) {
            Takes(h.over == name, ink, RoundedCornerShape(if (compact) 24.dp else 28.dp), Modifier.matchParentSize())
        }
    }
}

/** It is taken from there, to another device: a finger rests on it first, a mouse just pulls. */
@Composable
private fun Modifier.carries(air: Air, name: String, player: Player): Modifier {
    val view = LocalView.current
    val now by rememberUpdatedState(player)
    return pointerInput(air, name) {
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false)
            val begun = if (down.type == PointerType.Mouse) awaitTouchSlopOrCancellation(down.id) { c, _ -> c.consume() }
            else awaitLongPressOrCancellation(down.id)
            if (begun == null || !air.lift(name, now)) return@awaitEachGesture
            view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            fun at(o: Offset) = (air.covers[name]?.topLeft ?: Offset.Zero) + o
            var done = false
            try {
                air.carry(at(begun.position))
                done = drag(begun.id) {
                    it.consume()
                    if (air.carry(at(it.position))) view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                }
            } finally {
                // What played there may have ended meanwhile, and the card is not there any more.
                if (!done) air.held?.over = null
                val to = air.drop()
                if (to == "") Wunoo.continueHere(name, now.id)
                else if (to != null) Wunoo.offer(Parcel.Playing(now, name.ifEmpty { null }), to)
            }
        }
    }
}

/** Over the card of a device that could take what somebody holds. [over]: and would, if it were let go now. */
@Composable
private fun Takes(over: Boolean, ink: Color, shape: Shape, modifier: Modifier) {
    val lit by animateFloatAsState(if (over) .2f else 0f, tween(160), label = "takes")
    Spacer(modifier.clip(shape).drawBehind { drawRect(ink, alpha = lit) }.border(if (over) 5.dp else 2.dp, ink, shape))
}

/** Takes no more room once it is not [there], and is still seen for as much as it is [seen]. */
private fun Modifier.fades(there: Boolean, seen: () -> Float) = layout { m, c ->
    val whole = m.measure(c)
    layout(whole.width, if (there) whole.height else 0) { whole.place(0, 0) }
}.graphicsLayer { alpha = seen() }

/** What else can be done with a device. It says itself what there is. */
@Composable
private fun Tray(on: String, device: String, can: List<Ability>, ink: Color, fill: Color, onCamera: (() -> Unit)?, along: Boolean, onAlong: (() -> Unit)?, modifier: Modifier) {
    val activity = LocalContext.current as? Activity
    // To be asked for once more, by its id.
    var asks by remember { mutableStateOf("") }
    LaunchedEffect(asks) {
        delay(4000)
        asks = ""
    }
    FlowRow(modifier.padding(top = 6.dp, bottom = 10.dp), Arrangement.spacedBy(8.dp), Arrangement.spacedBy(8.dp)) {
        val soft = ink.copy(alpha = .12f)
        if (onCamera != null) Pill(say("Its camera"), fill = soft, ink = ink, icon = R.drawable.ic_camera, onClick = onCamera)
        if (onAlong != null) Pill(say("Play along"), fill = if (along) ink else soft, ink = if (along) fill else ink, icon = R.drawable.ic_everywhere, onClick = onAlong)
        for (a in can) key(a.id) {
            val sure = asks == a.id
            val picture = remember(a.picture) { a.picture.takeIf { it.isNotEmpty() }?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }?.asImageBitmap() }
            // What is on is filled, like a lamp.
            Pill(
                if (sure) say("{} now?", a.name) else a.name,
                fill = if (a.on || sure) ink else soft, ink = if (a.on || sure) fill else ink, icon = signOf(a.sign), picture = picture,
            ) {
                if (a.sure && !sure) asks = a.id
                else {
                    asks = ""
                    activity?.let { Wunoo.act(it, on, a) }
                }
            }
        }
        Pill(say("Ring"), fill = soft, ink = ink, icon = R.drawable.ic_bell) {
            if (!Wunoo.send(Msg.Ring(true), on)) Wunoo.toast(say("{} is not reachable right now", device))
        }
    }
}

private fun signOf(name: String) = when (name) {
    "lock" -> R.drawable.ic_lock
    "unlock" -> R.drawable.ic_unlock
    "sleep" -> R.drawable.ic_sleep
    "off" -> R.drawable.ic_off
    "light" -> R.drawable.ic_light
    else -> R.drawable.ic_app
}

/** What plays on a device, with all it takes to use it. */
@Composable
private fun On(
    s: Shown, on: String?, device: String, readAt: Long, volume: Int?, ink: Color, fill: Color,
    cover: Modifier, words: Modifier, all: Modifier, below: Modifier, controls: Modifier,
    buttons: @Composable RowScope.() -> Unit,
) = Column(all) {
    val (player, art, big, compact) = s
    // Not a local function: Compose takes references to one for equal, whatever player they
    // hold, and would go on telling the last player what is meant for this one.
    val act: (MediaAction) -> Unit = { Wunoo.control(on, player.id, it) }
    // Videos have wide pictures, and the sides of those matter.
    val wide = art != null && art.width > art.height * 1.3f
    val credit = listOf(player.artist, player.app).filter { it.isNotEmpty() }.joinToString()
    Spacer(Modifier.height(6.dp))
    // On a tablet a square one leaves room beside it, which is worth more to large words.
    if (big && !wide && LocalConfiguration.current.screenWidthDp >= 600) Row(horizontalArrangement = Arrangement.spacedBy(22.dp), verticalAlignment = Alignment.Bottom) {
        Art(art, ink, Modifier.weight(1f).aspectRatio(1f).then(cover))
        Column(Modifier.weight(1f).then(words)) {
            Txt(player.title, style = Type.display, color = ink, lines = 4)
            Spacer(Modifier.height(4.dp))
            Txt(credit, color = ink, lines = 2)
        }
    } else if (big) {
        Art(art, ink, Modifier.fillMaxWidth(if (wide) 1f else .6f).aspectRatio(if (wide) 16 / 9f else 1f).then(cover))
        Spacer(Modifier.height(14.dp))
        Txt(player.title, words, Type.title, ink, 2)
        Txt(credit, words, Type.small, ink, 1)
    } else if (largeLetters && !compact) {
        // They need all of the width, and what one presses is not to be far down.
        Art(art, ink, Modifier.size(if (wide) 76.dp * 16 / 9 else 76.dp, 76.dp).then(cover))
        Spacer(Modifier.height(10.dp))
        Txt(player.title, words, Type.title, ink, 2)
        Txt(credit, words, Type.small, ink, 1)
    } else Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
        val side = if (compact) 56.dp else 76.dp
        Art(art, ink, Modifier.size(if (wide && !compact) side * 16 / 9 else side, side).then(cover))
        Column(Modifier.weight(1f).then(words)) {
            Txt(player.title, style = if (compact) Type.strong else Type.title, color = ink, lines = if (compact) 1 else 2)
            Txt(credit, style = Type.small, color = ink, lines = 1)
        }
        if (compact) Box(words) { PlayPause(player.playing, device, ink, fill, large = false) { act(MediaAction.PlayPause) } }
    }
    Column(below) {
        Spacer(Modifier.height(if (compact) 8.dp else 12.dp))
        if (compact) {
            if (on != null && volume != null) Volume(on, device, volume, ink, controls.fillMaxWidth().height(40.dp))
        } else Column(controls) {
            // Where a finger put it, until the player has followed.
            val held = remember(player.id, player.title) { mutableStateOf<Long?>(null) }
            val running = position(player, if (on != null) readAt else null)
            val position = held.value ?: running
            Timeline(player, device, position, held, ink, act)
            Transport(player, position, held, ink, fill, on, device, volume, act)
        }
        Spacer(Modifier.height(if (compact) 8.dp else 12.dp))
        // Long words on a small screen stand below each other.
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) { buttons() }
    }
}

/** How long a card takes to get another size. */
private const val ROOM = 280

/** What is on a card, and in which of its forms. */
private data class Shown(val player: Player, val art: ImageBitmap?, val big: Boolean, val compact: Boolean)

/** Where something is on its [card], and where it was before the card got another form. */
private class Spot(private val card: Array<LayoutCoordinates?>) {
    var now by mutableStateOf(Rect.Zero)
        private set
    var was = Rect.Zero
        private set
    // The same as [now], for those who do not want to hear when it changes.
    private var last = Rect.Zero

    fun at(c: LayoutCoordinates) {
        last = card[0]?.takeIf { it.isAttached && c.isAttached }?.localBoundingBoxOf(c, false) ?: Rect.Zero
        now = last
    }

    val known get() = !last.isEmpty

    fun leave() {
        was = last
    }

    fun forget() {
        last = Rect.Zero
        was = Rect.Zero
    }
}

/** Those of a cover, also while it grows. */
private object Corners : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density) =
        Outline.Rounded(RoundRect(size.toRect(), CornerRadius(min(size.minDimension / 5, with(density) { ROUND.toPx() }))))
}

/** What waits to be played on a device, in the place of its icon. */
@Composable
private fun Guest(art: ImageBitmap?, ink: Color) {
    val breath by rememberInfiniteTransition(label = "waits").animateFloat(1f, .72f, infiniteRepeatable(tween(640), RepeatMode.Reverse), label = "waits")
    Art(art, ink, Modifier.fillMaxSize().graphicsLayer {
        alpha = breath
        scaleX = 1.12f - (1 - breath) / 3
        scaleY = scaleX
    })
}

/** What a cover lends, and what that makes of its card and of the foot of it. */
class Tint(val lent: UInt) {
    val card: Color
    val low: Color

    init {
        val (a, b) = cardColours(lent).map { Color(0xFF000000 or it.toLong()) }
        card = a
        low = b
    }
}

private val tints = LruCache<Int, Tint>(50)

/** The colour of the cover, if there is one. */
private fun tintOf(art: ByteArray?): Tint? {
    art ?: return null
    val key = art.contentHashCode()
    tints[key]?.let { return it }
    val b = BitmapFactory.decodeByteArray(art, 0, art.size) ?: return null
    val px = IntArray(32 * 32).also { Bitmap.createScaledBitmap(b, 32, 32, true).getPixels(it, 0, 32, 0, 0, 32, 32) }
    val rgb = ByteArray(px.size * 3) { (px[it / 3] shr (16 - it % 3 * 8)).toByte() }
    return tintOfCover(rgb)?.let(::Tint)?.also { tints.put(key, it) }
}

/** What the covers lend to this phone and to what is elsewhere, when the user wants that. */
class Tints(val here: Tint?, val there: Tint?)

@Composable
fun tintsOf(s: WunooState): Tints {
    if (!s.coverColors) return Tints(null, null)
    val here = s.here.firstOrNull()
    val all = s.online.mapNotNull { d -> s.there[d.id]?.players?.let { p -> p.find { it.playing } ?: p.firstOrNull() } }
    val there = all.find { it.playing && it.art != null } ?: all.find { it.art != null }
    val a = held(here?.art, here != null)
    val b = held(there?.art, all.isNotEmpty())
    return remember(a?.contentHashCode(), b?.contentHashCode()) { Tints(tintOf(a), tintOf(b)) }
}

/** Behind everything: a little of both, from the other devices at the top to this one below. */
@Composable
fun Ambient(t: Tints, content: @Composable BoxScope.() -> Unit) {
    val dark = isSystemInDarkTheme()
    val strong = palette.strong
    val p = remember(t.here?.lent, t.there?.lent, dark, strong) { paletteOf(t.here?.lent, t.there?.lent, dark, strong) }
    val top by animateColorAsState(p.groundThere, tween(400))
    val end by animateColorAsState(p.ground, tween(400))
    CompositionLocalProvider(LocalPalette provides p) {
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(top, end))), content = content)
    }
}

/**
 * The cover of something new takes a moment. Until then the last one stays, so that they can
 * follow each other.
 */
@Composable
private fun held(art: ByteArray?, playing: Boolean): ByteArray? {
    var last by remember { mutableStateOf(art) }
    LaunchedEffect(art?.contentHashCode(), playing) {
        if (art == null && playing) delay(1200)
        last = art
    }
    return if (playing) art ?: last else null
}

@Composable
private fun rememberArt(art: ByteArray?) = remember(art?.contentHashCode()) {
    art?.let { BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() }
}

@Composable
private fun Art(image: ImageBitmap?, ink: Color, modifier: Modifier) {
    Box(modifier.clip(Corners).background(ink.copy(alpha = .14f)), Alignment.Center) {
        Crossfade(image, animationSpec = tween(340), label = "cover") {
            Box(Modifier.fillMaxSize(), Alignment.Center) {
                if (it != null) Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                else Icon(painterResource(R.drawable.ic_play), null, Modifier.size(28.dp), ink)
            }
        }
    }
}

/** Where the player is by now. [readAt] is when it said so, if it is on another device. */
@Composable
private fun position(player: Player, readAt: Long?): Long {
    val total = player.durationMs?.toLong() ?: Long.MAX_VALUE
    var position by remember { mutableLongStateOf(0) }
    LaunchedEffect(player.id, player.title, player.playing, player.positionMs, player.speed, readAt) {
        while (true) {
            val base = player.positionMs?.toLong() ?: 0
            position = when {
                !player.playing -> base
                readAt != null -> base + Media.ran(player, readAt)
                else -> Media.now(player).positionMs?.toLong() ?: 0
            }.coerceIn(0, total)
            if (!player.playing) break
            delay(500)
        }
    }
    return position
}

@Composable
private fun Timeline(player: Player, device: String, position: Long, hold: MutableState<Long?>, ink: Color, act: (MediaAction) -> Unit) {
    var held by hold
    var dragging by remember { mutableStateOf(false) }
    LaunchedEffect(held, dragging) {
        if (held != null && !dragging) {
            delay(900)
            held = null
        }
    }
    val total = player.durationMs?.toLong() ?: return
    fun seek(to: Long) {
        held = to
        act(MediaAction.Seek(to.toULong()))
    }
    val go by rememberUpdatedState<(Long) -> Unit> { seek(it) }
    Column {
        Box(
            Modifier.fillMaxWidth().height(28.dp)
                .semantics {
                    contentDescription = player.title + ", " + device
                    // The time instead of a part in a hundred.
                    stateDescription = say("{} of {}", time(position), time(total))
                    progressBarRangeInfo = ProgressBarRangeInfo(position.toFloat().coerceIn(0f, total.toFloat()), 0f..total.toFloat().coerceAtLeast(1f))
                    if (player.canSeek) setProgress { go(it.toLong().coerceIn(0, total)); true }
                }
                .pointerInput(player.id, total, player.canSeek) {
                    if (player.canSeek) detectTapGestures { go((it.x / size.width * total).toLong().coerceIn(0, total)) }
                }
                .pointerInput(player.id, total, player.canSeek) {
                    fun at(x: Float) = (x / size.width * total).toLong().coerceIn(0, total)
                    if (player.canSeek) detectHorizontalDragGestures(
                        onDragStart = { dragging = true; held = at(it.x) },
                        onDragEnd = { held?.let { go(it) }; dragging = false },
                        onDragCancel = { held = null; dragging = false },
                    ) { c, _ -> held = at(c.position.x) }
                },
            Alignment.CenterStart,
        ) {
            val part = position.toFloat() / total.coerceAtLeast(1)
            Box(Modifier.fillMaxWidth().height(if (dragging) 8.dp else 4.dp).clip(CircleShape).background(ink.copy(alpha = if (palette.strong) .5f else .22f))) {
                Box(Modifier.fillMaxWidth(part).fillMaxHeight().background(ink))
            }
        }
        Row {
            Txt(time(position), Modifier.weight(1f), Type.small, ink)
            Txt(time(total), style = Type.small, color = ink)
        }
    }
}

@Composable
private fun Transport(
    player: Player, position: Long, held: MutableState<Long?>, ink: Color, fill: Color,
    on: String?, device: String, volume: Int?, act: (MediaAction) -> Unit,
) {
    val loud = on != null && volume != null
    // A single video has no next one, but there is always something to hear again.
    val skips = !player.canPrevious && !player.canNext && player.canSeek
    fun skip(by: Long) {
        val to = (position + by).coerceIn(0, player.durationMs?.toLong() ?: Long.MAX_VALUE)
        held.value = to
        act(MediaAction.Seek(to.toULong()))
    }
    Row(
        Modifier.fillMaxWidth().padding(top = 6.dp),
        Arrangement.spacedBy(if (loud) 4.dp else 16.dp, Alignment.CenterHorizontally), Alignment.CenterVertically,
    ) {
        if (skips) Round(R.drawable.ic_back10, say("Back 10 seconds"), ink) { skip(-10_000) }
        else Round(R.drawable.ic_previous, say("Previous") + ", " + device, ink, enabled = player.canPrevious) { act(MediaAction.Previous) }
        PlayPause(player.playing, device, ink, fill, large = true) { act(MediaAction.PlayPause) }
        if (skips) Round(R.drawable.ic_ahead10, say("Ahead 10 seconds"), ink) { skip(10_000) }
        else Round(R.drawable.ic_next, say("Next") + ", " + device, ink, enabled = player.canNext) { act(MediaAction.Next) }
        if (loud) Volume(on!!, device, volume!!, ink, Modifier.weight(1f).padding(start = 8.dp).height(48.dp))
    }
}

/**
 * How loud another device is: a bar one fills, so that nobody takes it for the time.
 * Android gives the volume keys to other devices only sometimes, so this is always here.
 */
@Composable
private fun Volume(on: String, device: String, percent: Int, ink: Color, modifier: Modifier) {
    // What the finger says, until the device agrees.
    var held by remember { mutableStateOf<Float?>(null) }
    val now by rememberUpdatedState(percent)
    LaunchedEffect(percent, held) {
        if (held != null) {
            delay(1500)
            held = null
        }
    }
    fun set(f: Float) {
        val to = (f.coerceIn(0f, 1f) * 100).roundToInt()
        if (to != held?.let { (it * 100).roundToInt() } ?: now) Wunoo.setVolume(on, to)
        held = f.coerceIn(0f, 1f)
    }
    val shown = held ?: (percent / 100f)
    Box(
        modifier.clip(CircleShape).background(ink.copy(alpha = .12f)).then(palette.rim(ink))
            .semantics {
                contentDescription = say("Volume of {}", device)
                progressBarRangeInfo = ProgressBarRangeInfo(shown, 0f..1f)
                setProgress { set(it); true }
            }
            .pointerInput(on) { detectTapGestures { set(it.x / size.width) } }
            .pointerInput(on) { detectHorizontalDragGestures { c, _ -> set(c.position.x / size.width) } },
        Alignment.CenterStart,
    ) {
        Box(Modifier.fillMaxWidth(shown).fillMaxHeight().background(ink.copy(alpha = .24f)))
        Icon(painterResource(R.drawable.ic_volume), null, Modifier.padding(start = 14.dp).size(22.dp), ink)
        if (held != null) Txt("${(shown * 100).roundToInt()}%", Modifier.align(Alignment.CenterEnd).padding(end = 16.dp), Type.small, ink, 1)
    }
}

fun time(ms: Long): String {
    val s = ms / 1000
    return if (s >= 3600) "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60) else "%d:%02d".format(s / 60, s % 60)
}
