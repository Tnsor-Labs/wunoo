package app.wunoo

import android.app.ActivityOptions
import app.wunoo.ui.WIDEST
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.layout.widthIn
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.heightIn
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import android.view.KeyEvent
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import app.wunoo.device.AppCalls
import app.wunoo.device.Opener
import app.wunoo.device.Screens
import app.wunoo.ui.onItsSide
import uniffi.wunoo.Can
import app.wunoo.ui.WishSheet
import app.wunoo.ui.FilesScreen
import app.wunoo.ui.Air
import app.wunoo.ui.Ambient
import app.wunoo.ui.Flights
import app.wunoo.ui.LocalAir
import app.wunoo.ui.NowScreen
import app.wunoo.ui.tintsOf
import app.wunoo.ui.PairScreen
import app.wunoo.ui.SendSheet
import app.wunoo.ui.SettingsScreen
import app.wunoo.ui.TouchpadScreen
import app.wunoo.ui.WunooTheme
import app.wunoo.ui.Txt
import app.wunoo.ui.Type
import app.wunoo.ui.missingAbilities
import app.wunoo.ui.palette

class MainActivity : ComponentActivity() {
    override fun onCreate(state: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(state)
        if (state == null) openLink(intent)
        setContent { WunooTheme { App() } }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        openLink(intent)
    }

    /** A pairing code scanned with the camera app. */
    private fun openLink(i: Intent) {
        i.data?.takeIf { it.scheme == "wunoo" }?.let { Wunoo.pairWithLink(it.toString()) }
    }

    override fun onStart() {
        super.onStart()
        visible = true
        Wunoo.reconnect()
        // They come back from the settings of Android with it, or without.
        Wunoo.share()
        LinkService.update(this)
        // In a call they are to see that screen, and whoever comes back wants to show it.
        if (AppCalls.talking.value != null) Screens.seen.value?.let { startActivity(ScreenActivity.intent(this, it)) }
    }

    override fun onStop() {
        visible = false
        super.onStop()
    }

    override fun onKeyDown(code: Int, e: KeyEvent): Boolean {
        val turn = volumeKeys ?: return super.onKeyDown(code, e)
        if (code != KeyEvent.KEYCODE_VOLUME_UP && code != KeyEvent.KEYCODE_VOLUME_DOWN) return super.onKeyDown(code, e)
        if (e.repeatCount == 0) turn(code == KeyEvent.KEYCODE_VOLUME_UP)
        return true
    }

    companion object {
        /** Takes the volume keys while a page has another use for them. Told whether it was "up". */
        var volumeKeys: ((Boolean) -> Unit)? = null

        @Volatile var visible = false
            private set
    }
}

private enum class Tab(private val english: String, val icon: Int) {
    Now("Now", R.drawable.ic_now),
    Touchpad("Touchpad", R.drawable.ic_devices),
    Files("Files", R.drawable.ic_files),
    Settings("Settings", R.drawable.ic_settings);

    // The language may be another one tomorrow, and these stay.
    val label get() = say(english)
}

private val pages get() = Tab.entries.map { Can(it.name.lowercase(), it.label, it.name.lowercase(), false) }

/** [made], [first] and [wish]: something else than what there is, for pictures of the pages. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun App(made: WunooState? = null, first: Int = 0, wish: String? = null) {
    val real by Wunoo.state.collectAsStateWithLifecycle()
    val s = made ?: real
    var tab by rememberSaveable { mutableStateOf(Tab.entries[first]) }
    var adding by rememberSaveable { mutableStateOf(false) }
    // Of the sheet that asks where something is to go.
    val keys = remember { FocusRequester() }
    var wishing by rememberSaveable { mutableStateOf(wish != null) }
    val context = LocalContext.current
    var missing by remember { mutableIntStateOf(missingAbilities(context)) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { missing = missingAbilities(context) }

    if (adding && s.paired.any { it.id == s.selected } && !s.pairing && s.code == null && s.toast?.startsWith(say("Paired")) == true) {
        adding = false
    }
    BackHandler(adding || tab != Tab.Now) { if (adding) adding = false else tab = Tab.Now }

    val air = remember { Air() }
    val life = LocalLifecycleOwner.current
    LaunchedEffect(air, life) {
        // What nobody saw is not shown later.
        life.repeatOnLifecycle(Lifecycle.State.STARTED) { Wunoo.crossings.collect(air::begin) }
    }
    val view = LocalView.current
    DisposableEffect(air, view) {
        Opener.opening = { peer ->
            air.coming(peer)?.let { ActivityOptions.makeScaleUpAnimation(view, it.left.toInt(), it.top.toInt(), it.width.toInt(), it.height.toInt()).toBundle() }
        }
        onDispose { Opener.opening = null }
    }

    CompositionLocalProvider(LocalAir provides air) { Ambient(tintsOf(s)) {
        // Again, for what it changed.
        val p = palette
        // Whoever hears the page, or has a keyboard, does not get to what lies behind a sheet.
        val behind = if (!wishing && s.sending == null) Modifier else Modifier.clearAndSetSemantics { }
            .focusProperties { onEnter = { if (wishing) cancelFocusChange() else keys.requestFocus() } }.focusGroup()
        BoxWithConstraints(Modifier.fillMaxSize().then(behind).statusBarsPadding().navigationBarsPadding().imePadding()) {
        // On a tablet, or a phone that lies on its side, the pages are named beside them.
        val wide = maxWidth >= 600.dp
        Row(Modifier.fillMaxSize()) {
        if (wide && s.known && s.paired.isNotEmpty() && !adding && s.code == null) Tabs(tab, true, { wishing = true }) { tab = it }
        Column(Modifier.weight(1f).fillMaxHeight().wrapContentWidth().widthIn(max = WIDEST).fillMaxWidth()) {
            // Otherwise it would seem for a moment as if all devices were forgotten.
            if (!s.known) return@Column
            if (s.paired.isEmpty() || adding || s.code != null) {
                PairScreen(s, made = if (made != null) "wunoo://pair?made=up&n=This%20tablet" else null, shown = made != null && first == 1, onCancel = if (adding) ({ adding = false }) else null)
                return@Column
            }
            // Pages come from the side they are on in the bar below.
            AnimatedContent(
                tab, Modifier.weight(1f).padding(top = 8.dp), label = "page",
                transitionSpec = {
                    val side = if (targetState > initialState) 1 else -1
                    (slideInHorizontally(tween(240)) { it / 10 * side } + fadeIn(tween(200, 40))) togetherWith
                        (slideOutHorizontally(tween(200)) { -it / 14 * side } + fadeOut(tween(110)))
                },
            ) { page -> Column(Modifier.fillMaxSize()) {
            val fill = Modifier.weight(1f)
            when (page) {
                Tab.Now -> {
                    if (missing > 0) Row(
                        Modifier.fillMaxWidth().clickable { tab = Tab.Settings }.padding(horizontal = 20.dp, vertical = 12.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Txt(say("Messages, calls and more need your OK"), Modifier.weight(1f), lines = 2)
                        Txt(say("Set up"), style = Type.strong)
                    }
                    NowScreen(s, fill, { tab = Tab.Files }, { adding = true })
                }
                Tab.Touchpad -> TouchpadScreen(s, fill)
                Tab.Files -> FilesScreen(s, fill)
                Tab.Settings -> SettingsScreen(s, fill) { adding = true }
            }
            } }
            // While typing, the room goes to the page.
            if (!wide && !WindowInsets.isImeVisible) Tabs(tab, false, { wishing = true }) { tab = it }
        }
        }
        }
        WishSheet(s, wishing, pages, wish.orEmpty(), { wishing = false }) { to -> Tab.entries.find { it.name.lowercase() == to }?.let { tab = it } }
        SendSheet(s, keys)
        Flights(air)
        AnimatedVisibility(
            s.toast != null, Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(16.dp, 4.dp),
            enter = slideInVertically { -it } + fadeIn(), exit = slideOutVertically { -it } + fadeOut(),
        ) {
            val text = remember { mutableStateOf("") }
            s.toast?.let { text.value = it }
            Txt(
                text.value,
                Modifier.semantics { liveRegion = LiveRegionMode.Polite }
                    .clip(RoundedCornerShape(24.dp)).background(p.ink).padding(horizontal = 22.dp, vertical = 14.dp),
                color = p.ground,
            )
        }
    } }
}

/** The pages: at the foot, where the thumb is, or at the side of a wide screen. */
@Composable
private fun Tabs(tab: Tab, side: Boolean, wish: () -> Unit, choose: (Tab) -> Unit) {
    val p = palette
    val at by animateFloatAsState(tab.ordinal.toFloat(), tween(240), label = "tab")

    // Under the page one is on. It goes along when that changes.
    val under = Modifier.drawBehind {
        val n = Tab.entries.size
        val part = if (side) Size(size.width, size.height / n) else Size(size.width / n, size.height)
        val x = if (side) 0f else if (layoutDirection == LayoutDirection.Rtl) size.width - part.width * (at + 1) else part.width * at
        val from = Offset(x, if (side) part.height * at else 0f)
        drawRoundRect(p.surface, from, part, CornerRadius(18.dp.toPx()))
        if (p.strong) drawRoundRect(p.edge, from, part, CornerRadius(18.dp.toPx()), Stroke(1.dp.toPx()))
    }

    // The longest name says how large all of them are.
    val measure = rememberTextMeasurer()
    val room = LocalConfiguration.current.screenWidthDp.dp
    val much = with(LocalDensity.current) { if (side) 76.dp.toPx() else ((room - 88.dp) / Tab.entries.size - 4.dp).toPx() }
    val longest = Tab.entries.maxOf { measure.measure(it.label, Type.small, maxLines = 1, softWrap = false).size.width }
    val style = Type.small.copy(fontSize = Type.small.fontSize * (much / longest).coerceIn(.45f, 1f))

    @Composable
    fun One(t: Tab, modifier: Modifier) = Column(
        modifier.clip(RoundedCornerShape(18.dp)).selectable(t == tab, role = Role.Tab) { choose(t) }.padding(vertical = if (side) 2.dp else 8.dp),
        Arrangement.Center, Alignment.CenterHorizontally,
    ) {
        val ink = if (t == tab) p.ink else p.muted
        Icon(painterResource(t.icon), null, Modifier.size(22.dp), ink)
        Txt(t.label, style = style, color = ink, one = true)
    }
    @Composable
    fun Wish(modifier: Modifier) = Box(modifier.clip(RoundedCornerShape(18.dp)).background(p.here).clickable(role = Role.Button) { wish() }, Alignment.Center) {
        Icon(painterResource(R.drawable.ic_keys), say("What would you like to do?"), Modifier.size(24.dp), p.onHere)
    }
    if (side) Column(Modifier.fillMaxHeight().padding(start = 12.dp), Arrangement.spacedBy(if (onItsSide) 8.dp else 12.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
        Wish(Modifier.size(56.dp))
        // They share what a phone on its side has left, or the last one would lose its name.
        Column(Modifier.weight(1f, fill = false).heightIn(max = 68.dp * Tab.entries.size).then(under).width(84.dp)) {
            for (t in Tab.entries) One(t, Modifier.fillMaxWidth().weight(1f))
        }
    } else Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        Row(under.weight(1f)) { for (t in Tab.entries) One(t, Modifier.weight(1f)) }
        Wish(Modifier.size(52.dp))
    }
}
