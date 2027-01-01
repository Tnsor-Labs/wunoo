package app.wunoo

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.BitmapFactory
import android.media.AudioManager
import android.os.Bundle
import android.os.PowerManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.Hyphens
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import app.wunoo.device.Media
import app.wunoo.device.Notices
import app.wunoo.device.Talks
import app.wunoo.ui.Pill
import app.wunoo.ui.Round
import app.wunoo.ui.Txt
import app.wunoo.ui.Type
import app.wunoo.ui.WunooTheme
import app.wunoo.ui.onItsSide
import app.wunoo.ui.palette
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch
import uniffi.wunoo.Msg

/** The call of another phone. It has the colour of where it is, and changes it when it comes over. */
class CallActivity : ComponentActivity() {
    private var phone by mutableStateOf("")
    private var asked: Asked? = null
    private val may = registerForActivityResult(ActivityResultContracts.RequestPermission()) {
        if (it) Talks.take(this, phone) else asked?.refused(say("Allow the microphone there, and come back"))
    }

    override fun onCreate(state: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(state)
        volumeControlStream = AudioManager.STREAM_VOICE_CALL
        read(intent, state == null)
        setContent { WunooTheme { Page() } }
        lifecycleScope.launch {
            combine(Talks.calls, Talks.now) { calls, now -> phone in calls || now?.phone == phone }.collect { if (!it) finish() }
        }
        // At the ear, a cheek would press the buttons.
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.RESUMED) {
                combine(Talks.now, Talks.loud) { now, loud -> now != null && !loud }.collect(::dark)
            }
        }
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.RESUMED) {
                try { awaitCancellation() } finally { dark(false) }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        read(intent, true)
    }

    private fun read(i: Intent, fresh: Boolean) {
        phone = i.getStringExtra(PHONE).orEmpty()
        Notices.cancelScreen(this)
        if (fresh && i.getBooleanExtra(TAKE, false)) take()
    }

    private val near: PowerManager.WakeLock? by lazy {
        val p = getSystemService(PowerManager::class.java)
        val what = PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK
        if (p.isWakeLockLevelSupported(what)) p.newWakeLock(what, "wunoo:call").apply { setReferenceCounted(false) } else null
    }

    @SuppressLint("WakelockTimeout") // It goes with the page.
    private fun dark(on: Boolean) {
        if (on) near?.acquire() else near?.release()
    }

    private fun take() {
        if (ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) return Talks.take(this, phone)
        asked = Asked(this, Manifest.permission.RECORD_AUDIO)
        may.launch(Manifest.permission.RECORD_AUDIO)
    }

    private fun tell(m: Msg) {
        if (!Wunoo.send(m, phone)) Wunoo.toast(say("{} is not reachable right now", Wunoo.nameOf(phone)))
    }

    @Composable
    private fun Page() {
        val p = palette
        val calls by Talks.calls.collectAsStateWithLifecycle()
        val now by Talks.now.collectAsStateWithLifecycle()
        val ways by Talks.ways.collectAsStateWithLifecycle()
        val s by Wunoo.state.collectAsStateWithLifecycle()
        val muted by Talks.muted.collectAsStateWithLifecycle()
        val loud by Talks.loud.collectAsStateWithLifecycle()
        // What it was about stays until the page is gone.
        var last by remember { mutableStateOf<Talks.Call?>(null) }
        val call = calls[phone] ?: last ?: return
        LaunchedEffect(call) { last = call }
        val talk = now?.takeIf { it.phone == phone }
        val here = talk?.on == true
        val name = s.peers.find { it.id == phone }?.name ?: say("the other phone")
        val way = remember(ways, s.peers, phone) { Talks.way(phone) }
        val fill by animateColorAsState(if (here) p.here else p.there, tween(420), label = "fill")
        val ink by animateColorAsState(if (here) p.onHere else p.onThere, tween(420), label = "ink")
        val dark = ink.luminance() < .5f
        SideEffect { WindowCompat.getInsetsController(window, window.decorView).run { isAppearanceLightStatusBars = dark; isAppearanceLightNavigationBars = dark } }
        val under by animateColorAsState(if (here) p.onHere else p.onThere, tween(420), label = "under")
        var clock by remember { mutableLongStateOf(Media.clock()) }
        LaunchedEffect(call.since) {
            while (call.since != null) {
                clock = Media.clock()
                delay(1000 - (clock - call.since).mod(1000L))
            }
        }
        // One below the other, what ends the call would be out of sight there.
        val low = onItsSide
        // On a small phone the buttons have to be in sight, too.
        val short = LocalConfiguration.current.screenHeightDp < 700
        val who = @Composable { at: Modifier ->
            Column(at, Arrangement.spacedBy(10.dp), Alignment.CenterHorizontally) {
                Face(call, ink, moves = talk != null && !here, side = if (low || short) 96.dp else 132.dp)
                Spacer(Modifier.size(12.dp))
                Txt(call.who, Modifier, Type.display.copy(textAlign = TextAlign.Center), ink, 2)
                val time = call.since?.takeIf { !call.rings }?.let { time(clock - it) + "   " }.orEmpty()
                Txt(
                    when {
                        talk?.away == true -> say("Waiting for {} to come back", Wunoo.nameOf(talk.via))
                        here -> time + if (muted) say("They cannot hear you") else say("You are talking on this {}", mine)
                        talk != null && call.rings -> say("Answering")
                        talk != null -> say("Bringing it here through {}", Wunoo.nameOf(talk.via))
                        call.rings -> if (call.app.isEmpty()) say("Calling {}", name) else say("Calling {} on {}", name, call.app)
                        else -> time + say("On {}", call.at?.let(Wunoo::nameOf) ?: name)
                    },
                    style = Type.body.copy(textAlign = TextAlign.Center), color = ink,
                )
            }
        }
        val does = @Composable { at: Modifier ->
            Column(at.widthIn(max = 420.dp), Arrangement.spacedBy(if (low) 20.dp else 28.dp), Alignment.CenterHorizontally) {
                if (talk == null && way == null) Txt(
                    say("To talk here, a computer with Wunoo and Linux has to be near {}, and paired with it by Bluetooth.", name),
                    style = Type.small.copy(textAlign = TextAlign.Center), color = ink,
                )
                Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
                    val each = Modifier.weight(1f)
                    if (talk != null) {
                        Does(each, if (muted) R.drawable.ic_muted else R.drawable.ic_mic, if (muted) say("Unmute") else say("Mute"), ink, fill, on = muted) { Talks.muted.value = !muted }
                        Does(each, R.drawable.ic_volume, say("Loudspeaker"), ink, fill, on = loud) { Talks.loud.value = !loud }
                    } else if (call.rings) {
                        Does(each, R.drawable.ic_silence, say("Silence"), ink, fill) { tell(Msg.CallSilence) }
                    }
                    Does(each, R.drawable.ic_hangup, if (call.rings) say("Decline") else say("Hang up"), ink, if (here) END else Color.White, solid = if (here) Color.White else END) { tell(Msg.CallEnd) }
                    if (talk == null && call.rings) Does(each, R.drawable.ic_call, say("Answer there"), ink, Color.White, solid = ANSWER) { tell(Msg.CallAnswer) }
                }
                if (talk != null) Pill(say("Talk on {}", name), Modifier.fillMaxWidth(), under.copy(alpha = .14f), under, R.drawable.ic_phone) { Talks.end() }
                else if (way != null) Pill(if (call.rings) say("Answer here") else say("Talk here"), Modifier.fillMaxWidth(), p.here, p.onHere, R.drawable.ic_here) { take() }
            }
        }
        val page = Modifier.fillMaxSize().background(fill).safeDrawingPadding()
        if (low) Row(page.padding(horizontal = 24.dp), Arrangement.spacedBy(24.dp), Alignment.CenterVertically) {
            for (side in listOf(who, does)) Box(Modifier.weight(1f).fillMaxHeight(), Alignment.Center) {
                Box(Modifier.verticalScroll(rememberScrollState()).padding(vertical = 16.dp), Alignment.Center) { side(Modifier) }
            }
        } else Column(page.verticalScroll(rememberScrollState()).padding(24.dp), Arrangement.SpaceBetween, Alignment.CenterHorizontally) {
            who(Modifier.padding(top = if (short) 12.dp else 40.dp))
            does(Modifier.padding(top = if (short) 20.dp else 32.dp))
        }
    }

    @Composable
    private fun Does(at: Modifier, icon: Int, label: String, ink: Color, inner: Color, on: Boolean = false, solid: Color? = null, act: () -> Unit) =
        Column(at, Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
            Round(icon, label, if (on || solid != null) inner else ink, Modifier.size(64.dp), large = true, solid = solid ?: if (on) ink else null, onClick = act)
            // With the largest letters one word would be longer than its share, so these do not grow quite as much.
            val part = minOf(1f, 1.35f / LocalDensity.current.fontScale)
            val style = Type.small.copy(fontSize = Type.small.fontSize * part, lineHeight = Type.small.lineHeight * part)
            Txt(label, style = style.copy(textAlign = TextAlign.Center, hyphens = Hyphens.Auto, lineBreak = LineBreak.Paragraph), color = ink, lines = 2)
        }

    /** Rings go out from it while the call is on its way. */
    @Composable
    private fun Face(call: Talks.Call, ink: Color, moves: Boolean, side: Dp) {
        val picture = remember(call.photo) { call.photo?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }?.asImageBitmap() }
        val goes = rememberInfiniteTransition(label = "goes")
        val t by goes.animateFloat(0f, 1f, infiniteRepeatable(tween(1800, easing = LinearEasing), RepeatMode.Restart), label = "t")
        val waves = moves || call.rings
        Box(
            Modifier.size(side).drawBehind {
                if (waves) for (i in 0..1) {
                    val at = (t + i / 2f) % 1f
                    drawCircle(ink.copy(alpha = .22f * (1 - at)), size.minDimension / 2 * (1 + .42f * at))
                }
            }.clip(CircleShape).background(ink.copy(alpha = .14f)),
            Alignment.Center,
        ) {
            if (picture != null) Image(picture, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            else Txt(call.who.firstOrNull { it.isLetter() }?.uppercase() ?: "#", style = Type.display.copy(fontSize = 52.sp, lineHeight = 60.sp), color = ink)
        }
    }

    companion object {
        private const val PHONE = "phone"
        private const val TAKE = "take"
        /** On blue it is the sign that has it, as red on blue can hardly be seen. */
        private val END = Color(0xFFB8243F)
        private val ANSWER = Color(0xFF0B6B3F)

        fun time(ms: Long): String {
            val s = maxOf(0, ms / 1000)
            return if (s >= 3600) "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60) else "%d:%02d".format(s / 60, s % 60)
        }

        /** [take]: whoever opens it has just said that they want to talk here. */
        fun intent(c: Context, phone: String, take: Boolean = false): Intent = Intent(c, CallActivity::class.java)
            .setAction("$phone $take").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra(PHONE, phone).putExtra(TAKE, take)
    }
}
