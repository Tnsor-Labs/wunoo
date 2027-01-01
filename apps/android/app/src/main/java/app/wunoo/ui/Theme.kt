package app.wunoo.ui

import android.app.UiModeManager
import android.content.Context
import android.os.Build
import android.provider.Settings
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.IndicationNodeFactory
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.FocusInteraction
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.LayoutModifier
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.node.DelegatableNode
import androidx.compose.ui.node.DelegatingNode
import androidx.compose.ui.node.DrawModifierNode
import androidx.compose.ui.node.invalidateDraw
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.wunoo.R
import app.wunoo.say
import kotlinx.coroutines.launch
import uniffi.wunoo.colours

/**
 * Colour says where things are. Cobalt is this phone, marigold is the computer;
 * neither is ever used as decoration. The desktop app follows the same rule.
 */
@Immutable
data class Palette(
    /** At the side of this phone, and at that of the others. */
    val ground: Color,
    val groundThere: Color,
    val surface: Color,
    val raised: Color,
    val ink: Color,
    val muted: Color,
    val line: Color,
    val edge: Color,
    val danger: Color,
    val here: Color,
    val onHere: Color,
    val hereLow: Color,
    val hereWords: Color,
    val there: Color,
    val onThere: Color,
    val thereLow: Color,
    val thereWords: Color,
    val mark: Color,
    val onMark: Color,
    val idle: Color,
    val onIdle: Color,
    val toHere: Color,
    val onToHere: Color,
    val toThere: Color,
    val onToThere: Color,
    /** Somebody needs what is written, and where things end, to stand out more. */
    val strong: Boolean,
) {
    /** Around what can be pressed, and what has a place of its own, for them. */
    fun rim(ink: Color = edge, shape: Shape = CircleShape) = if (strong) Modifier.border(1.dp, ink, shape) else Modifier
}

/**
 * All colours of the app. They are counted in the core, see colours.rs there, so that every app has the
 * same ones and all of them can be read. [here] and [there]: what the covers lend, as 0xRRGGBB.
 */
fun paletteOf(here: UInt?, there: UInt?, dark: Boolean, strong: Boolean): Palette {
    val c = colours(here, there, dark)
    fun of(rgb: UInt) = Color(0xFF000000 or rgb.toLong())
    return Palette(
        ground = of(c.groundHere),
        groundThere = of(c.groundThere),
        surface = of(c.surface),
        raised = of(c.raised),
        ink = of(c.ink),
        muted = of(if (strong) c.ink else c.muted),
        line = of(if (strong) c.ink else c.line),
        edge = of(if (strong) c.ink else c.edge),
        danger = of(c.danger),
        here = of(c.here),
        onHere = of(c.onHere),
        hereLow = of(c.hereLow),
        hereWords = of(c.hereWords),
        there = of(c.there),
        onThere = of(c.onThere),
        thereLow = of(c.thereLow),
        thereWords = of(c.thereWords),
        mark = of(c.mark),
        onMark = of(c.onMark),
        idle = of(c.idle),
        onIdle = of(c.onIdle),
        toHere = of(c.toHere),
        onToHere = of(c.onToHere),
        toThere = of(c.toThere),
        onToThere = of(c.onToThere),
        strong = strong,
    )
}

/** Whether somebody has asked Android for more contrast, by either of its two ways. */
private fun wantsContrast(c: Context): Boolean {
    val more = Build.VERSION.SDK_INT >= 34 && (c.getSystemService(UiModeManager::class.java)?.contrast ?: 0f) >= .5f
    // It has no name for apps, and some phones may refuse to tell.
    return more || runCatching { Settings.Secure.getInt(c.contentResolver, "high_text_contrast_enabled", 0) == 1 }.getOrDefault(false)
}

val LocalPalette = compositionLocalOf<Palette> { error("no theme around this") }
val palette @Composable get() = LocalPalette.current

private val Familjen = FontFamily(
    Font(R.font.familjen_regular, FontWeight.Normal),
    Font(R.font.familjen_medium, FontWeight.Medium),
    Font(R.font.familjen_semibold, FontWeight.SemiBold),
    Font(R.font.familjen_bold, FontWeight.Bold),
)

object Type {
    val display = TextStyle(fontFamily = Familjen, fontSize = 28.sp, lineHeight = 32.sp, fontWeight = FontWeight.Bold)
    val title = TextStyle(fontFamily = Familjen, fontSize = 20.sp, lineHeight = 25.sp, fontWeight = FontWeight.Bold)
    val body = TextStyle(fontFamily = Familjen, fontSize = 16.sp, lineHeight = 22.sp)
    val strong = body.copy(fontWeight = FontWeight.SemiBold)
    val small = TextStyle(fontFamily = Familjen, fontSize = 14.sp, lineHeight = 19.sp)
}

@Composable
fun WunooTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val context = LocalContext.current
    // It may have been changed while the app was away.
    var strong by remember { mutableStateOf(wantsContrast(context)) }
    LifecycleResumeEffect(Unit) {
        strong = wantsContrast(context)
        onPauseOrDispose {}
    }
    val p = remember(dark, strong) { paletteOf(null, null, dark, strong) }
    val scheme = (if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme()).copy(
        primary = p.here, onPrimary = p.onHere, background = p.ground, surface = p.surface, onSurface = p.ink,
        surfaceVariant = p.raised, outline = p.line, error = p.danger,
    )
    MaterialTheme(colorScheme = scheme) {
        CompositionLocalProvider(LocalPalette provides p, LocalTextStyle provides Type.body, LocalIndication provides Reached, content = content)
    }
}

/** What can be pressed has a ring once the keys of a keyboard are there, and gives way under a finger as elsewhere. */
private data object Reached : IndicationNodeFactory {
    override fun create(interactionSource: InteractionSource): DelegatableNode = object : DelegatingNode() {
        init {
            delegate(ripple().create(interactionSource))
            delegate(Ring(interactionSource, own = false))
        }
    }
}

/** Only the ring, for what would look odd in a shade. It may go [beside] it, where there is no room within. */
data class Ringed(val beside: Dp = 0.dp) : IndicationNodeFactory {
    override fun create(interactionSource: InteractionSource): DelegatableNode = Ring(interactionSource, beside)
}

private class Ring(
    private val source: InteractionSource,
    private val beside: Dp = 0.dp,
    /** Or something else has drawn what is within before this. */
    private val own: Boolean = true,
) : Modifier.Node(), DrawModifierNode {
    private var there = false

    override fun onAttach() {
        coroutineScope.launch {
            source.interactions.collect {
                when (it) {
                    is FocusInteraction.Focus -> there = true
                    is FocusInteraction.Unfocus -> there = false
                    else -> return@collect
                }
                invalidateDraw()
            }
        }
    }

    override fun ContentDrawScope.draw() {
        if (own) drawContent()
        if (!there) return
        // Two of them, so that one is to be seen on any colour.
        fun ring(at: Float, color: Color) {
            val r = (size.minDimension / 2).coerceAtMost(26.dp.toPx()) - at
            val x = at - beside.toPx()
            drawRoundRect(color, Offset(x, at), Size(size.width - 2 * x, size.height - 2 * at), CornerRadius(r), Stroke(2.dp.toPx()))
        }
        ring(1.dp.toPx(), Color(0xFF14172E))
        ring(3.dp.toPx(), Color.White)
    }
}

/** So large that a line holds two or three words. Then names get all of its width, and more lines instead of an end cut off. */
val largeLetters: Boolean
    @Composable @ReadOnlyComposable get() = LocalDensity.current.fontScale >= 1.5f

/** A phone on its side: there is room beside things, and hardly any below them. */
val onItsSide: Boolean
    @Composable @ReadOnlyComposable get() = LocalConfiguration.current.run { screenHeightDp < 480 && screenWidthDp > screenHeightDp }

/** A window as on a computer: a tablet on its side, or DeX. There is room for two things beside each other. */
val roomy: Boolean
    @Composable @ReadOnlyComposable get() = LocalConfiguration.current.screenWidthDp >= 840

/** No page gets wider than that, or what belongs together would be far apart. */
val WIDEST = 1240.dp

@Composable
fun Txt(
    text: String,
    modifier: Modifier = Modifier,
    style: TextStyle = Type.body,
    color: Color = palette.ink,
    lines: Int = Int.MAX_VALUE,
    /** It is rather a little smaller than cut off, for names and such on small screens with large letters. */
    fits: Boolean = false,
    /** Its place is for one line, however large the letters are. */
    one: Boolean = false,
) {
    val most = if (one) 1 else if (lines <= 4 && largeLetters) lines + 2 else lines
    Text(
        text, modifier, color = color, style = style, maxLines = most, overflow = TextOverflow.Ellipsis, softWrap = most > 1,
        autoSize = if (fits) TextAutoSize.StepBased(style.fontSize * .7f, style.fontSize, .5.sp) else null,
    )
}

/** In a row that breaks, it goes to the next line rather than being cut off. */
object Whole : LayoutModifier {
    override fun MeasureScope.measure(measurable: Measurable, constraints: Constraints): MeasureResult {
        val p = measurable.measure(constraints)
        return layout(p.width, p.height) { p.place(0, 0) }
    }

    override fun IntrinsicMeasureScope.minIntrinsicWidth(measurable: IntrinsicMeasurable, height: Int) = measurable.maxIntrinsicWidth(height)
}

@Composable
fun Pill(
    text: String,
    modifier: Modifier = Modifier,
    fill: Color = palette.raised,
    ink: Color = palette.ink,
    icon: Int? = null,
    /** Instead of the icon, and with its own colours. */
    picture: ImageBitmap? = null,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    Row(
        modifier
            .alpha(if (enabled) 1f else .45f)
            .clip(CircleShape)
            .background(fill)
            .then(palette.rim(ink))
            .clickable(enabled, role = Role.Button, onClick = onClick)
            .heightIn(min = 48.dp)
            .padding(horizontal = 20.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (picture != null) Image(picture, null, Modifier.size(22.dp))
        else if (icon != null) Icon(painterResource(icon), null, Modifier.size(20.dp), ink)
        // One word is rather a little smaller than broken in two.
        val word = ' ' !in text
        Txt(text, style = Type.strong.copy(textAlign = TextAlign.Center), color = ink, lines = 1, fits = word && largeLetters, one = word)
    }
}

@Composable
fun Round(
    icon: Int,
    label: String,
    ink: Color,
    modifier: Modifier = Modifier,
    large: Boolean = false,
    /** Filled with this: the one thing to press. */
    solid: Color? = null,
    enabled: Boolean = true,
    onClick: () -> Unit,
) = Round(label, ink, modifier, large, solid, enabled, onClick) {
    Crossfade(icon, animationSpec = tween(140), label = "icon") {
        Icon(painterResource(it), label, Modifier.size(if (large) 26.dp else 22.dp), ink)
    }
}

/** Play and pause, and all that is in between: the two halves of the one are the bars of the other. */
@Composable
fun PlayPause(playing: Boolean, on: String, ink: Color, fill: Color, large: Boolean, onClick: () -> Unit) {
    // More than one device may be playing.
    val word = (if (playing) say("Pause") else say("Play")) + ", " + on
    Round(word, fill, large = large, solid = ink, onClick = onClick) {
        val t by animateFloatAsState(if (playing) 1f else 0f, tween(240), label = "play")
        val path = remember { Path() }
        Canvas(Modifier.size(if (large) 26.dp else 22.dp).semantics { contentDescription = word }) {
            val k = size.width / 24
            fun at(play: Float, pause: Float) = (play + (pause - play) * t) * k
            path.rewind()
            path.moveTo(at(9f, 7f), 6 * k)
            path.lineTo(at(14f, 9.5f), at(9f, 6f))
            path.lineTo(at(14f, 9.5f), at(15f, 18f))
            path.lineTo(at(9f, 7f), 18 * k)
            path.close()
            path.moveTo(at(14f, 14.5f), at(9f, 6f))
            path.lineTo(at(19f, 17f), at(12f, 6f))
            path.lineTo(at(19f, 17f), at(12f, 18f))
            path.lineTo(at(14f, 14.5f), at(15f, 18f))
            path.close()
            drawPath(path, fill)
            drawPath(path, fill, style = Stroke(2 * k, join = StrokeJoin.Round))
        }
    }
}

@Composable
private fun Round(
    label: String, ink: Color, modifier: Modifier = Modifier, large: Boolean = false, solid: Color? = null,
    enabled: Boolean = true, onClick: () -> Unit, content: @Composable () -> Unit,
) {
    Box(
        modifier
            .alpha(if (enabled) 1f else .35f)
            .size(if (large) 56.dp else 48.dp)
            .clip(CircleShape)
            .background(solid ?: if (large) ink.copy(alpha = .18f) else Color.Transparent)
            // So that two beside each other do not touch.
            .then(if (palette.strong) Modifier.padding(2.dp).then(palette.rim(ink)) else Modifier)
            .clickable(enabled, onClickLabel = label, role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { content() }
}
