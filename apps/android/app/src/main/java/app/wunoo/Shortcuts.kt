package app.wunoo

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import androidx.annotation.RequiresApi
import android.graphics.drawable.Icon
import android.content.ComponentName
import android.app.StatusBarManager
import android.content.Intent
import android.graphics.Canvas
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import android.system.Os
import android.system.OsConstants
import android.util.Patterns
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.core.content.ContextCompat
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.createBitmap
import androidx.core.graphics.drawable.IconCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.wunoo.device.Along
import app.wunoo.device.Abilities
import app.wunoo.device.Cameras
import app.wunoo.device.Keep
import app.wunoo.device.Microphones
import app.wunoo.device.Talks
import app.wunoo.device.Media
import app.wunoo.device.Opener
import app.wunoo.device.Received
import app.wunoo.device.Ringer
import app.wunoo.ui.SendSheet
import app.wunoo.ui.WunooTheme
import app.wunoo.ui.kindIcon
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.wunoo.FileSource
import uniffi.wunoo.Handoff
import uniffi.wunoo.MediaAction

/** Invisible, until it has to ask which device. */
abstract class AskingActivity : ComponentActivity() {
    protected fun ask() {
        enableEdgeToEdge()
        setContent {
            WunooTheme {
                val s by Wunoo.state.collectAsStateWithLifecycle()
                SendSheet(s)
                LaunchedEffect(s.sending) { if (s.sending == null) finish() }
            }
        }
    }
}

/** Wunoo, and each device by name, in the share sheet of every app. */
class ShareActivity : AskingActivity() {
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        handle(intent)
    }

    /** Shared again while the previous files are still being opened. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    private var busy = 0

    private fun handle(intent: Intent) {
        busy++
        Wunoo.scope.launch(Dispatchers.Main.immediate) {
            // Files wait for a device that is away, so they need not wait for it here.
            if (files(intent).isEmpty()) Wunoo.awake(intent.getStringExtra(Intent.EXTRA_SHORTCUT_ID))
            else Wunoo.state.first { it.known }
            busy--
            take(intent)
        }
    }

    private fun take(intent: Intent) {
        val files = files(intent)
        val text = intent.getStringExtra(Intent.EXTRA_TEXT)
        // A device picked in the share sheet itself.
        val to = intent.getStringExtra(Intent.EXTRA_SHORTCUT_ID)?.takeIf { id -> Wunoo.state.value.paired.any { it.id == id } }
        var asking = false
        when {
            files.isNotEmpty() -> {
                // Access to the files ends with this activity, so open them before it does.
                busy++
                Wunoo.scope.launch {
                    val sources = withContext(Dispatchers.IO) { files.mapNotNull { Files.open(this@ShareActivity, it) } }
                    val asks = if (sources.isEmpty()) false.also { Wunoo.toast(say("That could not be read")) }
                    else Wunoo.offer(Parcel.Files(sources), to)
                    runOnUiThread {
                        busy--
                        if (asks) ask() else if (busy == 0 && Wunoo.state.value.sending == null) finish()
                    }
                }
                return
            }
            text != null -> {
                val m = Patterns.WEB_URL.matcher(text)
                val link = generateSequence { if (m.find()) m.group() else null }.firstOrNull { it.startsWith("http") }
                val from = referrer?.takeIf { it.scheme == "android-app" }?.host
                asking = if (link != null) Wunoo.sendLink(link, intent.getStringExtra(Intent.EXTRA_SUBJECT).orEmpty(), from, to)
                else Wunoo.offer(Parcel.Text(text), to)
            }
        }
        if (asking) ask() else if (busy == 0) finish()
    }

    @Suppress("DEPRECATION")
    private fun files(i: Intent): List<Uri> = when (i.action) {
        Intent.ACTION_SEND_MULTIPLE -> i.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty()
        else -> listOfNotNull(i.getParcelableExtra<Uri>(Intent.EXTRA_STREAM))
    }.filter { it.scheme == "content" } // Never our own files by path.
}

object Files {
    fun send(c: Context, uris: List<Uri>, to: String?) {
        if (uris.isNotEmpty()) Wunoo.scope.launch(Dispatchers.IO) {
            val files = uris.mapNotNull { open(c, it) }
            if (files.isEmpty()) Wunoo.toast(say("That could not be read")) else Wunoo.offer(Parcel.Files(files), to)
        }
    }

    fun open(c: Context, uri: Uri): FileSource? = runCatching {
        var name = "file"
        c.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) name = it.getString(0) ?: name
        }
        val pfd = c.contentResolver.openFileDescriptor(uri, "r") ?: return null
        val seekable = pfd.statSize >= 0 &&
            runCatching { Os.lseek(pfd.fileDescriptor, 0, OsConstants.SEEK_SET) }.isSuccess
        if (seekable) return FileSource(name, pfd.statSize.toULong(), null, pfd.detachFd())
        // Streams from the cloud: resuming needs a real file.
        pfd.close()
        val dir = File(c.cacheDir, "outgoing").apply { mkdirs() }
        dir.listFiles()?.filter { System.currentTimeMillis() - it.lastModified() > 86_400_000 }?.forEach { it.delete() }
        val copy = File.createTempFile("share", null, dir)
        c.contentResolver.openInputStream(uri)!!.use { i -> copy.outputStream().use { i.copyTo(it) } }
        FileSource(name, copy.length().toULong(), copy.path, null)
    }.onFailure { android.util.Log.w("wunoo", "cannot open shared file", it) }.getOrNull()
}

/**
 * Invisible, for actions that Android only allows from the foreground: reading the
 * clipboard, and opening another app.
 */
class QuickActivity : AskingActivity() {
    private val pick = registerForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isEmpty()) return@registerForActivityResult finish()
        Wunoo.scope.launch(Dispatchers.IO) {
            val files = uris.mapNotNull { Files.open(this@QuickActivity, it) }
            val asks = files.isNotEmpty() && Wunoo.offer(Parcel.Files(files))
            runOnUiThread { if (asks) ask() else finish() }
        }
    }

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        when (intent.action) {
            CONTINUE, LIKELY, LOCK -> {
                Wunoo.scope.launch(Dispatchers.Main.immediate) {
                    Wunoo.awake()
                    if (!isDestroyed) begin()
                }
                return
            }
            FILES -> return pick.launch(arrayOf("*/*"))
            OPEN -> {
                @Suppress("DEPRECATION")
                val b = intent.getBundleExtra("item")!!
                // The other device played on until this tap.
                val late = if (b.getBoolean("playing")) Media.clock() - b.getLong("at") else 0
                val speed = b.getFloat("speed").takeIf { it > 0 }
                val item = Handoff(
                    b.getString("id")!!, b.getString("url")!!, b.getString("title")!!, b.getString("subtitle")!!,
                    b.getLong("position", -1).takeIf { it >= 0 }?.let { (it + (late * (speed ?: 1f)).toLong()).toULong() }, null, b.getBoolean("playing"), "", false, speed,
                )
                Opener.open(this, intent.getStringExtra("peer")!!, item)
            }
            RECEIVED -> return Received(intent.getStringExtra("folder")!!, intent.getStringExtra("file")).open(this, ::finish)
            CLIPBOARD -> return // Needs focus, see below.
        }
        finish()
    }

    /** The other devices are there now, if they are around. */
    private fun begin() {
        when (intent.action) {
            CONTINUE -> if (Wunoo.continueThere()) return ask()
            LIKELY -> if (Wunoo.continueLikely()) return ask()
            LOCK -> {
                val (computer, lock) = Wunoo.state.value.lock ?: return finish()
                return Wunoo.act(this, computer.id, lock, ::finish)
            }
        }
        finish()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus && intent.action == CLIPBOARD) {
            Wunoo.sendClipboard(this)
            finish()
        }
    }

    companion object {
        const val CONTINUE = "continue"
        const val LIKELY = "likely"
        const val FILES = "files"
        const val CLIPBOARD = "clipboard"
        const val LOCK = "lock"
        private const val OPEN = "open"
        private const val RECEIVED = "received"

        fun intent(c: Context, what: String): Intent = Intent(c, QuickActivity::class.java).setAction(what)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

        fun received(c: Context, r: Received): Intent = intent(c, RECEIVED).putExtra("folder", r.folder).putExtra("file", r.file)

        fun open(c: Context, peer: String, i: Handoff): Intent = intent(c, OPEN).putExtra("peer", peer).putExtra(
            "item",
            Bundle().apply {
                putString("id", i.id)
                putString("url", i.url)
                putString("title", i.title)
                putString("subtitle", i.subtitle)
                putLong("position", i.positionMs?.toLong() ?: -1)
                putBoolean("playing", i.playing)
                putFloat("speed", i.speed ?: 0f)
                putLong("at", Media.clock())
            },
        )
    }
}

abstract class QuickTile(private val action: String) : TileService() {
    private var looks: Job? = null

    protected open fun Tile.describe(s: WunooState) = Unit

    /** For as long as somebody sees it. */
    override fun onStartListening() {
        looks?.cancel()
        looks = Wunoo.scope.launch(Dispatchers.Main) { Wunoo.state.collect(::show) }
    }

    override fun onStopListening() {
        looks?.cancel()
    }

    private fun show(s: WunooState) {
        qsTile?.apply {
            state = if (s.online.isNotEmpty()) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
            subtitle = if (s.online.size > 1) say("{} devices", s.online.size) else s.paired.firstOrNull()?.name
            describe(s)
            updateTile()
        }
    }

    @Suppress("DEPRECATION", "StartActivityAndCollapseDeprecated")
    override fun onClick() {
        val i = QuickActivity.intent(this, action)
        if (Build.VERSION.SDK_INT >= 34) {
            startActivityAndCollapse(PendingIntent.getActivity(this, 0, i, PendingIntent.FLAG_IMMUTABLE))
        } else {
            startActivityAndCollapse(i)
        }
    }
}

/** One tile, in either direction: whatever plays, to where it does not play yet. */
class ContinueTile : QuickTile(QuickActivity.LIKELY) {
    override fun Tile.describe(s: WunooState) {
        val (player, from) = s.move ?: (null to null)
        label = when {
            player == null -> getString(R.string.tile_continue)
            from != null -> say("Continue here")
            s.online.size == 1 -> say("Continue on {}", s.online[0].name)
            else -> say("Continue on…")
        }
        if (player != null) subtitle = player.title
        // Lit while there is something to move.
        state = if (player != null && s.online.isNotEmpty()) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
    }
}

/** Locks the computer, or unlocks it, if it lets a phone do that. */
class LockTile : QuickTile(QuickActivity.LOCK) {
    override fun Tile.describe(s: WunooState) {
        val (computer, lock) = s.lock ?: (null to null)
        val locked = lock?.sign == Abilities.UNLOCK
        // Of which computer stands below it.
        if (lock != null) label = lock.name
        icon = Icon.createWithResource(this@LockTile, if (locked) R.drawable.ic_lock else R.drawable.ic_unlock)
        subtitle = computer?.name
        // Lit while it is open.
        state = if (lock == null) Tile.STATE_UNAVAILABLE else if (locked) Tile.STATE_INACTIVE else Tile.STATE_ACTIVE
    }

    override fun onClick() {
        val (computer, lock) = Wunoo.state.value.lock ?: return
        // Nobody has to show who they are to lock it.
        if (lock.prove) super.onClick() else Wunoo.act(computer.id, lock)
    }
}

class ClipboardTile : QuickTile(QuickActivity.CLIPBOARD)
class FilesTile : QuickTile(QuickActivity.FILES)

/** Puts our tiles into the control centre without the user having to look for them. */
object Tiles {
    class Entry(val service: Class<*>, val label: Int, val icon: Int)

    val all = listOf(
        Entry(ContinueTile::class.java, R.string.tile_continue, R.drawable.ic_wunoo),
        Entry(FilesTile::class.java, R.string.tile_files, R.drawable.ic_up),
        Entry(ClipboardTile::class.java, R.string.tile_clipboard, R.drawable.ic_clip),
        Entry(LockTile::class.java, R.string.tile_lock, R.drawable.ic_lock),
    )

    @RequiresApi(33)
    fun add(c: Context, t: Entry) = c.getSystemService(StatusBarManager::class.java).requestAddTileService(
        ComponentName(c, t.service), c.getString(t.label), Icon.createWithResource(c, t.icon), c.mainExecutor,
    ) { r ->
        if (r == StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ALREADY_ADDED) Wunoo.toast(say("Already in the control centre"))
    }
}

class ActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == STOP_RINGING) {
            Ringer.stop(context)
            return
        }
        if (intent.action == STOP_SHOWING) return ScreenService.stop(context)
        if (intent.action == HEAR_HERE) return ScreenService.sound(context, false)
        if (intent.action == STOP_ALONG) {
            Along.stop(context)
            return AlongService.stop(context)
        }
        if (intent.action == STOP_LENDING) return Cameras.stop(context)
        if (intent.action == STOP_HEARING) return Microphones.stop(context)
        if (intent.action == MUTE || intent.action == UNMUTE) return Microphones.mute(intent.action == MUTE)
        if (intent.action == HANG_UP) return Talks.hangUp()
        if (intent.action == TALK_THERE) return Talks.end()
        if (intent.action == TALK_MUTE || intent.action == TALK_UNMUTE) {
            Talks.muted.value = intent.action == TALK_MUTE
            return
        }
        if (intent.action == TALK) return Wunoo.talkOn(intent.getStringExtra("computer"))
        if (intent.action == STOP_KEEPING) {
            intent.getStringExtra("computer")?.let { Keep.wish(context, it, false) }
            return
        }
        if (intent.action == CANCEL) {
            intent.getStringExtra("transfer")?.let(Wunoo::cancelTransfer)
            return
        }
        // The widget is still there when the app is not.
        val wait = goAsync()
        Wunoo.scope.launch(Dispatchers.Main.immediate) {
            Wunoo.awake(intent.getStringExtra("device"))
            play(intent)
            wait.finish()
        }
    }

    private fun play(intent: Intent) {
        val device = intent.getStringExtra("device")
        val s = Wunoo.state.value
        if (device == null) {
            // On this phone; only the widget asks for that.
            val mine = s.here.firstOrNull() ?: return
            if (intent.action == PLAY_PAUSE) Wunoo.control(null, mine.id, MediaAction.PlayPause)
            return
        }
        val player = s.best(device) ?: return
        when (intent.action) {
            HERE -> Wunoo.continueHere(device, player.id)
            PLAY_PAUSE -> Wunoo.control(device, player.id, if (player.playing) MediaAction.Pause else MediaAction.Play)
            NEXT -> Wunoo.control(device, player.id, MediaAction.Next)
            PREVIOUS -> Wunoo.control(device, player.id, MediaAction.Previous)
        }
    }

    companion object {
        const val TALK = "talk"
        const val TALK_THERE = "talk_there"
        const val TALK_MUTE = "talk_mute"
        const val TALK_UNMUTE = "talk_unmute"
        const val HANG_UP = "hang_up"
        const val HERE = "here"
        const val PLAY_PAUSE = "play_pause"
        const val NEXT = "next"
        const val PREVIOUS = "previous"
        const val STOP_RINGING = "stop_ringing"
        const val STOP_SHOWING = "stop_showing"
        const val HEAR_HERE = "hear_here"
        const val STOP_LENDING = "stop_lending"
        const val STOP_ALONG = "stop_along"
        const val STOP_HEARING = "stop_hearing"
        const val MUTE = "mute"
        const val UNMUTE = "unmute"
        const val STOP_KEEPING = "stop_keeping"
        const val CANCEL = "cancel"
    }
}

/** Offers every paired device by name in the system's share sheet. */
object ShareTargets {
    private const val CATEGORY = "app.wunoo.DEVICE"
    private const val SIZE = 324
    private var shown: List<Any>? = null

    @Synchronized
    fun update(c: Context, s: WunooState) {
        val devices = s.paired.take(ShortcutManagerCompat.getMaxShortcutCountPerActivity(c).coerceAtMost(4))
        // The system limits how often this may change; batteries and the like do not matter.
        val now = devices.map { listOf(it.id, it.name, it.kind) }.sortedBy { it.toString() }
        if (now == shown) return
        shown = now
        val list = devices.map { d ->
            ShortcutInfoCompat.Builder(c, d.id)
                .setShortLabel(d.name)
                .setIcon(IconCompat.createWithAdaptiveBitmap(picture(c, kindIcon(d.kind))))
                .setCategories(setOf(CATEGORY))
                .setIntent(Intent(c, MainActivity::class.java).setAction(Intent.ACTION_VIEW))
                .setLongLived(true)
                .build()
        }
        runCatching { ShortcutManagerCompat.setDynamicShortcuts(c, list) }
            .onFailure { android.util.Log.w("wunoo", "no share targets", it) }
    }

    private fun picture(c: Context, icon: Int) = createBitmap(SIZE, SIZE).also { b ->
        val canvas = Canvas(b)
        canvas.drawColor(Color.rgb(0xFF, 0xB5, 0x24))
        ContextCompat.getDrawable(c, icon)!!.mutate().apply {
            setTint(Color.rgb(0x2A, 0x1C, 0x00))
            // Launchers cut the outer third away.
            setBounds(SIZE * 32 / 100, SIZE * 32 / 100, SIZE * 68 / 100, SIZE * 68 / 100)
            draw(canvas)
        }
    }
}
