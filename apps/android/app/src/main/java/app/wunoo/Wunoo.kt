package app.wunoo

import android.annotation.SuppressLint
import android.app.Activity
import android.app.Application
import android.content.res.Configuration
import android.content.res.Resources
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.os.PersistableBundle
import android.os.SystemClock
import android.provider.Settings
import app.wunoo.device.Along
import app.wunoo.device.Abilities
import app.wunoo.device.Bluetooth
import app.wunoo.device.Calls
import app.wunoo.device.Copies
import app.wunoo.device.Elsewhere
import app.wunoo.device.Media
import app.wunoo.device.Microphones
import app.wunoo.device.Near
import app.wunoo.device.News
import app.wunoo.device.Notices
import app.wunoo.device.FarFolders
import app.wunoo.device.Folders
import app.wunoo.device.Opener
import app.wunoo.device.Keep
import app.wunoo.device.Photos
import app.wunoo.device.Reception
import app.wunoo.device.Ringer
import app.wunoo.device.Camera
import app.wunoo.device.Cameras
import app.wunoo.device.Hands
import app.wunoo.device.Hush
import app.wunoo.device.Screens
import app.wunoo.device.Talks
import app.wunoo.device.Sees
import app.wunoo.device.Visits
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import uniffi.wunoo.Ability
import uniffi.wunoo.beginsSo
import uniffi.wunoo.hasPreview
import uniffi.wunoo.lookInFolder
import uniffi.wunoo.DeviceKind
import uniffi.wunoo.Direction
import uniffi.wunoo.Ear
import uniffi.wunoo.Entry
import uniffi.wunoo.Event
import uniffi.wunoo.Hand
import uniffi.wunoo.EventSink
import uniffi.wunoo.FarFile
import uniffi.wunoo.FarWriter
import android.util.Log
import uniffi.wunoo.FileSource
import uniffi.wunoo.Handoff
import uniffi.wunoo.MediaAction
import uniffi.wunoo.Msg
import uniffi.wunoo.Node
import uniffi.wunoo.NodeConfig
import uniffi.wunoo.Peer
import uniffi.wunoo.PeerStatus
import uniffi.wunoo.Photo
import uniffi.wunoo.Player
import uniffi.wunoo.TransferState
import uniffi.wunoo.TransferUpdate
import uniffi.wunoo.Show
import uniffi.wunoo.Choir
import uniffi.wunoo.Viewer
import uniffi.wunoo.Watched
import uniffi.wunoo.WunooException
import uniffi.wunoo.copiedPlace
import uniffi.wunoo.enableLogging
import uniffi.wunoo.handoffFromLink
import uniffi.wunoo.handoffFromPlayer

class WunooApp : Application() {
    override fun onCreate() {
        super.onCreate()
        speak(this)
        Wunoo.init(this)
    }

    override fun onConfigurationChanged(to: Configuration) {
        super.onConfigurationChanged(to)
        speak(this)
        Notices.createChannels(this)
        News.createChannels(this)
    }
}

/** Whether this is one, as Android draws the line. */
val isTablet get() = Resources.getSystem().configuration.smallestScreenWidthDp >= 600

/** The device this runs on, among those that something is looked for on. */
const val HERE = ""

/** What people call the device in their hands. */
val mine get() = if (isTablet) say("tablet") else say("phone")

/** What the screens show. */
data class WunooState(
    val name: String = "",
    /** [peers] has been read, which takes a moment after the start. */
    val known: Boolean = false,
    val peers: List<Peer> = emptyList(),
    val selected: String? = null,
    /** Playing on this phone. */
    val here: List<Player> = emptyList(),
    /** Playing on each computer, and when we heard about it. */
    val there: Map<String, Remote> = emptyMap(),
    val volumes: Map<String, Int> = emptyMap(),
    /** What else can be done with each device, as it says itself. */
    val abilities: Map<String, List<Ability>> = emptyMap(),
    /** Those that let the others look through their files, as they said last, and whether they may change them, too. */
    val lends: Map<String, Boolean> = emptyMap(),
    /** The other devices may change the files on this phone. */
    val letsChange: Boolean = false,
    /** Goes on through the internet where the other devices are not near. */
    val fromAnywhere: Boolean = false,
    /** Who this phone is on a call with, and the computer that has its sound, if any. */
    val call: String? = null,
    val callSound: String? = null,
    /** The device on which they talk, if that computer only passes it on. */
    val callAt: String? = null,
    val transfers: List<TransferUpdate> = emptyList(),
    /** The latest pictures on other phones; null for one that does not allow it. */
    val photos: Map<String, List<Photo>?> = emptyMap(),
    /** The folder on another device that is open here. */
    val folder: Folder? = null,
    /** Under the folder, if one was opened out of it. */
    val search: Search? = null,
    /** Files that were copied on another device last, unless something else was since. */
    val copied: Copied? = null,
    val code: PairCode? = null,
    val pairing: Boolean = false,
    val pairError: String? = null,
    val toast: String? = null,
    /** The player being handed over, while its link is looked up and opened. */
    val moving: String? = null,
    val syncClipboard: Boolean = true,
    /** What comes in on the other devices is shown here, too. */
    val showNews: Boolean = false,
    /** Cards take the colour of the cover, not of where it plays. */
    val coverColors: Boolean = true,
    /** The latest photos of other phones stand on the first page of a large screen. */
    val photosFirst: Boolean = true,
    /** Something waits for the user to choose a device. */
    val sending: Parcel? = null,
    /** The device that sees the screen of this one. */
    val shownTo: String? = null,
    /** That one is out of reach, and sees it again when it is back. */
    val shownAway: Boolean = false,
) {
    data class Remote(val players: List<Player>, val at: Long)
    /** So many of them, and what the first is called. */
    data class Copied(val on: String, val id: String, val name: String, val count: Int) {
        /** Where they are on that device. */
        val place get() = copiedPlace(id)
        val all get() = if (count > 1) say("{} and {} more", name, count - 1) else name
    }
    /** [entries] is null until the device has answered. */
    data class Folder(
        val on: String,
        val path: String,
        /** What is looked for below it, if anything. */
        val find: String = "",
        /** One gets no further up than here. */
        val top: String = "",
        val entries: List<Entry>? = null,
        val more: Boolean = false,
        val problem: String? = null,
        /** By path. `null` while one is on its way, and empty if there is none. */
        val previews: Map<String, ByteArray?> = emptyMap(),
    ) {
        fun full(e: Entry) = if (path.isEmpty()) e.name else "$path/${e.name}"
    }
    /** What is looked for on all devices, and what each of them has found so far. */
    data class Search(val find: String, val all: Map<String, Folder>) {
        /** What begins that way, then the newest, whoever has it. */
        val found by lazy {
            all.values.flatMap { f -> f.entries.orEmpty().map { f to it } }
                .sortedWith(compareBy({ !beginsSo(it.second.name, find) }, { -it.second.modifiedMs.toLong() }))
        }
    }

    /** Whatever is open of that device. */
    fun inFolders(on: String, change: (Folder) -> Folder) = copy(
        folder = folder?.let { if (it.on == on) change(it) else it },
        search = search?.let { s -> s.all[on]?.let { s.copy(all = s.all + (on to change(it))) } ?: s },
    )
    data class PairCode(val peer: String, val name: String, val code: String, val waiting: Boolean = false)

    /** Everything paired, reachable ones first. */
    val paired get() = peers.filter { it.status != PeerStatus.NEARBY }
        .sortedWith(compareBy({ it.status != PeerStatus.CONNECTED }, { it.name.lowercase() }))
    val nearby get() = peers.filter { it.status == PeerStatus.NEARBY }
    val online get() = peers.filter { it.status == PeerStatus.CONNECTED }

    /** What a device is about: what plays, or else what was there first. */
    fun best(device: String): Player? = there[device]?.players?.let { all -> all.find { it.playing } ?: all.firstOrNull() }

    /** What "continue" most likely means right now: the player, and where it is. */
    val move: Pair<Player, String?>?
        get() {
            val mine = here.firstOrNull()
            val away = online.mapNotNull { d -> best(d.id)?.let { it to d.id } }
            return mine?.takeIf { it.playing }?.let { it to null }
                ?: away.find { it.first.playing } ?: mine?.let { it to null } ?: away.firstOrNull()
        }

    /** What the touchpad moves the pointer on. */
    val computers get() = paired.filter { it.kind == DeviceKind.LAPTOP || it.kind == DeviceKind.DESKTOP }
    val computer: Peer?
        get() = computers.find { it.id == selected && it.isOnline } ?: computers.firstOrNull()

    /** The computer that can be locked from here, or unlocked, and which of the two it is. */
    val lock: Pair<Peer, Ability>?
        get() = computers.sortedBy { it.id != selected }.firstNotNullOfOrNull { d ->
            abilities[d.id]?.find { it.sign == Abilities.LOCK || it.sign == Abilities.UNLOCK }?.let { d to it }
        }

    /** Where [p] could go. Files wait for a device that is away; the rest is about now. */
    fun targets(p: Parcel): List<Peer> = when (p) {
        is Parcel.Files -> paired
        is Parcel.Playing -> online.filter { it.id != p.from }
        else -> online
    }
}

val Peer.isOnline get() = status == PeerStatus.CONNECTED

/** Something to send, while it may not be decided yet where. */
sealed interface Parcel {
    /** What plays on [from], or on this phone. */
    data class Playing(val player: Player, val from: String?) : Parcel
    data class Link(val item: Handoff, val player: String?) : Parcel
    data class Text(val text: String) : Parcel
    data object Screen : Parcel
    data class Files(val files: List<FileSource>) : Parcel {
        /** Not sent after all: they are open, and nobody else will close them. */
        fun close() = files.forEach { f ->
            f.fd?.let { runCatching { ParcelFileDescriptor.adoptFd(it).close() } }
        }
    }
}

/** What is seen to go from one device to another. */
enum class Goods { Plays, Files, Page, Text }

/**
 * Something leaves one device for another. Without [what], nothing came of it, and it comes back
 * from there. No device is this phone.
 */
data class Crossing(val what: Goods?, val from: String?, val to: String?, val title: String = "")

/**
 * The phone's side of Wunoo. Lives as long as the process; [LinkService] keeps the
 * process alive while something is paired.
 */
@SuppressLint("StaticFieldLeak") // Holds the application context only.
object Wunoo {
    lateinit var context: Context
        private set
    private val _state = MutableStateFlow(WunooState())
    val state: StateFlow<WunooState> = _state

    /** Whoever has just connected, also if its last connection never seemed to end. */
    val connected = MutableSharedFlow<String>(extraBufferCapacity = 16)

    /** For whoever wants to see it. */
    val crossings = MutableSharedFlow<Crossing>(extraBufferCapacity = 16)
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    /** Events are handled one at a time, in order. */
    private val events = Channel<Event>(Channel.UNLIMITED)
    private var node: Node? = null
    private val started = AtomicBoolean(false)
    /** When [WunooState.known] turned true. */
    @Volatile private var knownAt = Long.MAX_VALUE
    private val prefs by lazy { context.getSharedPreferences("wunoo", Context.MODE_PRIVATE) }

    /** Handoffs on their way out, and the player to pause on arrival. */
    private val leaving = mutableMapOf<String, String?>()

    /** Asked of the key, to be passed on to the value. */
    private val passing = ConcurrentHashMap<String, Pair<String, Long>>()

    /** Handoffs passed on between two other devices. */
    private class Passed(val from: String, val to: String, val title: String)
    private val passed = ConcurrentHashMap<String, Passed>()

    fun init(app: Context) {
        context = app
        Notices.createChannels(app)
        News.createChannels(app)
        Hush.end(app)
        _state.update {
            it.copy(
                name = prefs.getString("name", null) ?: defaultName(),
                syncClipboard = prefs.getBoolean("clipboard", true),
                showNews = prefs.getBoolean("news", false),
                coverColors = prefs.getBoolean("coverColors", true),
                photosFirst = prefs.getBoolean("photosFirst", true),
                letsChange = prefs.getBoolean("letsChange", false),
                fromAnywhere = prefs.getBoolean("fromAnywhere", false),
            )
        }
        start()
    }

    private fun defaultName(): String =
        Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL

    private fun start() {
        if (!started.compareAndSet(false, true)) return
        Visits.start(context)
        scope.launch(Dispatchers.IO) {
            enableLogging(BuildConfig.DEBUG)
            val downloads = File(
                Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "Wunoo",
            )
            val n = try {
                Node.start(
                    NodeConfig(
                        dataDir = context.noBackupFilesDir.resolve("node").path,
                        downloadDir = downloads.path,
                        name = _state.value.name,
                        kind = if (isTablet) DeviceKind.TABLET else DeviceKind.PHONE,
                        os = "Android ${Build.VERSION.RELEASE}",
                        port = 0u,
                        discovery = true,
                        onBattery = true,
                        camera = Camera.any(context),
                        microphone = Microphones.any(context),
                        along = true,
                    ),
                    object : EventSink {
                        override fun onEvent(event: Event) {
                            // Whoever uses this phone from another device should not wait for anything here.
                            if (event is Event.Message && Hands.take(event.peer, event.msg)) return
                            events.trySend(event)
                        }
                    },
                )
            } catch (e: WunooException) {
                toast(say("Wunoo could not start: {}", e.message))
                _state.update { it.copy(known = true) }
                return@launch
            }
            node = n
            n.setAway(_state.value.fromAnywhere)
            knownAt = SystemClock.elapsedRealtime()
            _state.update { it.copy(peers = n.peers(), known = true) }
            share()
            launch { runCatching { Folders.lookIntoBin() } }
            launch { Abilities.watch(context) }
            launch { FarFolders.watch(context) }
            LinkService.update(context)
            Near.look(context, false)
            launch(Dispatchers.Main) {
                state.map { listOf(it.there, it.online, it.volumes, it.here, it.callSound) }.distinctUntilChanged()
                    .collect { Elsewhere.update(context, state.value) }
            }
            for (e in events) {
                // One bad message must not end the loop.
                runCatching { handle(e) }.onFailure { android.util.Log.e("wunoo", "event failed", it) }
            }
        }
    }

    // Outgoing

    fun send(msg: Msg, to: String): Boolean = node?.send(to, msg) == true

    /** Pointer and keys. Losing one because the computer just left needs no words. */
    fun toComputer(msg: Msg) {
        _state.value.computer?.let { send(msg, it.id) }
    }

    fun broadcast(msg: Msg) {
        node?.broadcast(msg)
    }

    /** Sends, and says so if it cannot. */
    private fun trySend(msg: Msg, to: String) {
        if (!send(msg, to)) toast(unreachable(to))
    }

    private fun cross(what: Goods, from: String?, to: String?, title: String = "") {
        crossings.tryEmit(Crossing(what, from, to, title))
    }

    /** What went [from] one device [to] another did not get anywhere. */
    private fun crossBack(from: String?, to: String?) {
        crossings.tryEmit(Crossing(null, to, from))
    }

    private fun unreachable(id: String) = say("{} is not reachable right now", nameOf(id))

    // What, then where

    /**
     * The app may have been started just to do something with another device, and then it takes a
     * moment until that is there. Waits for the one called [to], or for whatever is around. If the
     * app was running before, whoever is not there now is away.
     */
    suspend fun awake(to: String? = null) {
        val ours = state.first { it.known }.paired
        fun left() = knownAt + 6_000 - SystemClock.elapsedRealtime()
        if (ours.isEmpty() || left() !in 1..6_000) return
        val one = ours.find { it.id == to } ?: ours.singleOrNull()
        val there = { s: WunooState -> s.online.any { one == null || it.id == one.id } }
        if (withTimeoutOrNull(800) { state.first(there) } == null) {
            toast(say("Looking for {}", one?.name ?: say("your devices")))
            withTimeoutOrNull(left()) { state.first(there) }
        }
        // The first that is there may not be the one that is meant.
        if (one == null) withTimeoutOrNull(1_000) { state.first { s -> s.paired.all { it.isOnline } } }
        // And what it plays and can do it says right after.
        delay(200)
    }

    /**
     * Sends if there is one place to send to, and asks if there are more. Returns
     * whether it asks; the screen that called then shows [WunooState.sending].
     */
    fun offer(p: Parcel, to: String? = null): Boolean {
        if (to != null) return false.also { deliver(p, to) }
        val s = _state.value
        val targets = s.targets(p)
        when (targets.size) {
            0 -> {
                (p as? Parcel.Files)?.close()
                val only = s.paired.singleOrNull()
                toast(
                    when {
                        only != null -> unreachable(only.id)
                        s.paired.isEmpty() -> say("Pair a device first")
                        else -> say("No other device is reachable right now")
                    },
                )
            }
            1 -> deliver(p, targets[0].id)
            else -> {
                (s.sending as? Parcel.Files)?.close()
                _state.update { it.copy(sending = p) }
                return true
            }
        }
        return false
    }

    fun chosen(to: String) {
        val p = _state.value.sending ?: return
        _state.update { it.copy(sending = null) }
        deliver(p, to)
    }

    fun keepIt() {
        val p = _state.value.sending ?: return
        _state.update { it.copy(sending = null) }
        (p as? Parcel.Files)?.close()
    }

    private fun deliver(p: Parcel, to: String) {
        when (p) {
            is Parcel.Files -> sendFiles(p, to)
            is Parcel.Link -> if (hand(p.item, p.player, to)) cross(goodsOf(p.item), null, to, p.item.title)
            Parcel.Screen -> Screens.offer(context, to)
            is Parcel.Text ->
                if (send(Msg.Clipboard(p.text.take(MAX_CLIPBOARD)), to)) {
                    toast(say("Sent to {}'s clipboard", nameOf(to)))
                    cross(Goods.Text, null, to)
                } else toast(unreachable(to))
            is Parcel.Playing -> {
                if (p.from == null) return give(Media.now(p.player), to)
                passing[p.from] = to to Media.clock()
                if (send(Msg.HandoffRequest(p.player.id), p.from)) return cross(Goods.Plays, p.from, to, p.player.title)
                passing.remove(p.from)
                toast(unreachable(p.from))
            }
        }
    }

    fun reconnect() {
        node?.reconnect()
    }

    fun networkChanged() {
        node?.networkChanged()
    }

    /** This phone may have got or lost an address. */
    fun addressesChanged() {
        node?.addressesChanged()
    }

    fun inBluetooth(peer: String) = node?.inBluetooth(peer)

    /** See [Near]. The node closes [fd]. */
    fun link(fd: Int, peer: String?) {
        node?.link(fd, peer) ?: ParcelFileDescriptor.adoptFd(fd).close()
    }

    private fun goodsOf(item: Handoff) = if (item.playing || item.positionMs != null) Goods.Plays else Goods.Page

    private fun sendFiles(p: Parcel.Files, to: String) {
        try {
            node?.sendFiles(to, p.files)
            if (_state.value.online.none { it.id == to }) return toast(say("Will be sent when {} is back", nameOf(to)))
            if (!MainActivity.visible) toast(say("Sending to {}", nameOf(to)))
            cross(Goods.Files, null, to)
        } catch (e: WunooException) {
            toast(e.message ?: say("Could not send"))
        }
    }

    fun setVolume(on: String, percent: Int) {
        _state.update { it.copy(volumes = it.volumes + (on to percent)) }
        send(Msg.SetVolume(percent.toUByte()), on)
    }

    /** Files that [to] asked for. Nobody here needs to hear about it. */
    fun answer(files: List<FileSource>, to: String) {
        try {
            node?.sendFiles(to, files)
        } catch (e: WunooException) {
            send(Msg.Problem(e.message ?: say("Could not send")), to)
        }
    }

    /** To a device that keeps what is taken here, see [Keep]. The id under which it goes, or none. */
    fun sendPhotos(files: List<FileSource>, to: String): String? =
        runCatching { node?.sendPhotos(to, files) }.onFailure { Log.w("wunoo", "cannot send new photos", it) }.getOrNull()

    private var looking = false
    private var glancing = false

    /** The latest pictures on other phones, from now on. */
    fun lookAtPhotos() {
        looking = true
        broadcast(Msg.PhotosAsk)
    }

    /** The same for the first page, where nobody has asked for them. So it is not done over mobile data. */
    fun glanceAtPhotos() {
        if (glancing) return
        glancing = true
        for (d in state.value.online) if (!d.outside) send(Msg.PhotosAsk, d.id)
    }

    fun setPhotosFirst(on: Boolean) {
        prefs.edit().putBoolean("photosFirst", on).apply()
        _state.update { it.copy(photosFirst = on) }
        if (!on) toast(say("In the settings you can show them again."))
    }

    /** With [top] it was found by looking on all devices, and one gets no further up from there. */
    fun browse(on: String, path: String = "", top: String = "") {
        if (!send(Msg.FolderAsk(path, ""), on)) return toast(unreachable(on))
        _state.update { it.copy(folder = WunooState.Folder(on, path, top = top)) }
    }

    /** Looks for a name in the folder that is open and below; an empty one ends that. */
    fun findInFolder(text: String) {
        val f = _state.value.folder ?: return
        val find = text.trim()
        if (find == f.find) return
        // Asked again when it is back, if it is away now.
        send(Msg.FolderAsk(f.path, find), f.on)
        _state.update { it.copy(folder = WunooState.Folder(f.on, f.path, find, f.top)) }
    }

    /** Every device looks for that among its files, and answers as soon as it can. */
    fun findEverywhere(text: String) {
        val find = text.trim()
        if (_state.value.search?.find == find) return
        val on = if (find.isEmpty()) emptyList() else _state.value.online.map { it.id }
        // Here, too, as far as Android lets this app look.
        val all = if (find.isEmpty() || !Folders.allowed()) on else on + HERE
        _state.update { s -> s.copy(folder = null, search = WunooState.Search(find, all.associateWith { WunooState.Folder(it, "", find) })) }
        for (d in on) send(Msg.FolderAsk("", find), d)
        if (HERE in all) scope.launch(Dispatchers.IO) {
            val look = runCatching { lookInFolder(Folders.root, "", find) }.getOrNull()
            _state.update { s ->
                // Only for what is still looked for.
                s.inFolders(HERE) { if (it.find == find) it.copy(entries = look?.entries.orEmpty(), more = look?.more == true) else it }
            }
        }
    }

    /** Opens a folder in the one that is open, or a file: where it is, if that device can do that. */
    fun browseInto(f: WunooState.Folder, e: Entry) {
        val path = f.full(e)
        when {
            f.on == HERE -> Folders.open(context, path, e.folder)
            e.folder -> browse(f.on, path, if (_state.value.folder == null) path else f.top)
            // Whatever no app here can open is at least there then.
            f.on !in _state.value.lends || !FarFolders.open(context, f.on, path) -> fetch(f, e)
        }
    }

    /** All that a device lends, in Android's own app for files. */
    fun showInFiles(on: String) {
        if (!FarFolders.show(context, on)) toast(say("There is no app for files on this {}", mine))
    }

    /** A copy of a file in that folder. */
    fun fetch(f: WunooState.Folder, e: Entry) {
        trySend(Msg.FileWant(f.full(e)), f.on)
        toast(say("Getting {} from {}", e.name.substringAfterLast('/'), nameOf(f.on)))
    }

    fun fetch(c: WunooState.Copied) {
        trySend(Msg.FileWant(c.place), c.on)
        toast(say("Getting {} from {}", c.all, nameOf(c.on)))
    }

    /** A file of that folder came into view. */
    fun preview(f: WunooState.Folder, e: Entry) {
        val path = f.full(e)
        if (e.folder || path in f.previews || !hasPreview(e.name)) return
        _state.update { s -> s.inFolders(f.on) { it.copy(previews = it.previews + (path to null)) } }
        if (f.on != HERE) send(Msg.PreviewAsk(path), f.on)
        else scope.launch(Folders.few) {
            val image = Folders.square(path)
            _state.update { s -> s.inFolders(HERE) { it.copy(previews = it.previews + (path to image)) } }
        }
    }

    fun browseUp() {
        val f = _state.value.folder ?: return _state.update { it.copy(search = null) }
        if (f.find.isNotEmpty()) browse(f.on, f.path, f.top)
        else if (f.path == f.top) _state.update { it.copy(folder = null) }
        else browse(f.on, f.path.substringBeforeLast('/', ""), f.top)
    }

    fun stopBrowsing() = _state.update { it.copy(folder = null, search = null) }

    fun fetchPhoto(on: String, photo: Photo) {
        trySend(Msg.PhotoWant(photo.id), on)
    }

    fun cancelTransfer(id: String) = node?.cancelTransfer(id)

    fun clearTransfers() = _state.update { s ->
        s.copy(transfers = s.transfers.filterNot { it.finished })
    }

    // Handoff

    /** Moves what plays on this phone to another device. Returns whether it has to ask which. */
    fun continueThere(playerId: String? = null): Boolean {
        val here = _state.value.here
        val player = here.find { it.id == playerId } ?: here.find { it.playing } ?: here.firstOrNull()
        if (player == null) {
            toast(say("Nothing is playing on this {}", mine))
            return false
        }
        return offer(Parcel.Playing(player, null))
    }

    fun onCall(who: String?) {
        _state.update { it.copy(call = who, callSound = if (who == null) null else it.callSound, callAt = if (who == null) null else it.callAt) }
        LinkService.update(context)
    }

    /** Moves the sound of the call on this phone to another device, or back from it. Only a computer takes it without a word. */
    fun talkOn(device: String?) {
        val s = _state.value
        when {
            device == null -> s.callSound?.let { trySend(Msg.CallTalk(false), it) }
            s.computers.any { it.id == device } -> trySend(Msg.CallTalk(true), device)
            else -> {
                trySend(Msg.CallOffer(node?.id() ?: return), device)
                toast(say("Waiting for somebody at {}", nameOf(device)))
            }
        }
    }

    /** Where the call on this phone can go: any computer, and through one of them also the other phones. */
    fun talkers(s: WunooState): List<Peer> {
        val me = node?.id()
        val carries = Talks.ways.value.any { (via, phones) -> me in phones && s.online.any { it.id == via } }
        return s.online.filter { p -> p.id != (s.callAt ?: s.callSound) && (carries || s.computers.any { it.id == p.id }) }
    }

    /** The "Continue" tile. Returns whether it has to ask where to. */
    fun continueLikely(): Boolean {
        val (player, from) = _state.value.move ?: run {
            toast(say("Nothing is playing on any of your devices"))
            return false
        }
        if (from == null) return offer(Parcel.Playing(player, null))
        continueHere(from, player.id)
        return false
    }

    private fun give(player: Player, to: String) {
        if (_state.value.online.none { it.id == to }) return toast(unreachable(to))
        _state.update { it.copy(moving = player.id) }
        cross(Goods.Plays, null, to, player.title)
        scope.launch {
            val item = withContext(Dispatchers.IO) { handoffFromPlayer(player) }
            if (item == null) {
                _state.update { it.copy(moving = null) }
                val text = say("{} does not say what it is playing. Use Share inside the app instead.", player.app)
                toast(text)
                crossBack(null, to)
                send(Msg.Problem(text), to)
            } else {
                // It played on while the link was looked up.
                val latest = _state.value.here.find { it.id == player.id && it.title == player.title } ?: player
                hand(item.copy(positionMs = Media.now(latest).positionMs), player.id, to)
                // Normally the answer ends this; do not wait for ever.
                delay(8000)
                _state.update { it.copy(moving = null) }
            }
        }
    }

    /**
     * A link shared from another app. If that app is playing, the position goes along:
     * sharing a video from YouTube continues it at the same second.
     */
    fun sendLink(url: String, title: String, fromPackage: String?, to: String?): Boolean {
        val item = handoffFromLink(url, title)
        if (item == null) {
            toast(say("Only web links can be sent"))
            return false
        }
        val source = Media.playerForLink(url, fromPackage)?.let(Media::now)
        val link = Parcel.Link(
            item.copy(
                title = item.title.ifEmpty { source?.title.orEmpty() },
                positionMs = source?.positionMs,
                durationMs = source?.durationMs,
                playing = source?.playing ?: false,
                speed = source?.speed,
            ),
            source?.id,
        )
        return offer(link, to)
    }

    private fun hand(item: Handoff, player: String?, to: String): Boolean {
        synchronized(leaving) { leaving[item.id] = player }
        if (send(Msg.Handoff(item), to)) return true
        synchronized(leaving) { leaving.remove(item.id) }
        toast(unreachable(to))
        crossBack(null, to)
        return false
    }

    /** What [peer] handed over was opened here, or not. */
    fun opened(peer: String, item: Handoff, ok: Boolean, detail: String = "") {
        if (ok) cross(goodsOf(item), peer, null, item.title) else crossBack(peer, null)
        send(Msg.HandoffResult(item.id, ok, detail), peer)
    }

    /** Brings what plays on another device to this phone. */
    fun continueHere(from: String, playerId: String?) {
        passing.remove(from)
        if (!send(Msg.HandoffRequest(playerId), from)) return toast(unreachable(from))
        val there = _state.value.there[from]?.players.orEmpty()
        cross(Goods.Plays, from, null, there.find { it.id == playerId }?.title.orEmpty())
    }

    /** [on] is another device, or this phone. */
    fun control(on: String?, player: String, action: MediaAction) =
        if (on != null) trySend(Msg.MediaCommand(player, action), on) else Media.control(player, action)

    /**
     * Hands what [from] gave us to the device it is meant for. The two need not know
     * each other.
     */
    private fun passOn(from: String, to: String, item: Handoff) {
        passed[item.id] = Passed(from, to, item.title)
        if (send(Msg.Handoff(item), to)) return
        passed.remove(item.id)
        toast(unreachable(to))
        send(Msg.HandoffResult(item.id, false, unreachable(to)), from)
    }

    // Screens, see [Screens]

    /** See [app.wunoo.ui.GiveScreen]. */
    fun giveApp(file: String) = runCatching { node?.giveApp(file) }.getOrNull()
    fun watchScreen(peer: String, id: String, viewer: Viewer) = node?.watchScreen(peer, id, viewer)
    fun refreshScreen(id: String) = node?.refreshScreen(id)
    fun useScreen(peer: String, id: String): Hand? = node?.useScreen(peer, id)
    fun hear(peer: String): Ear? = node?.hear(peer)
    fun listen(peer: String): Ear? = node?.listen(peer)
    fun playAlong(peer: String): Ear? = node?.playAlong(peer)
    fun choir(): Choir? = node?.choir()
    fun stopWatching(id: String) = node?.stopWatching(id)
    fun showScreen(peer: String, id: String, stays: Boolean, watched: Watched): Show? = node?.showScreen(peer, id, stays, watched)
    fun shownTo(peer: String?, away: Boolean = false) = _state.update { it.copy(shownTo = peer, shownAway = away) }

    // Clipboard

    /** Android lets only the app in front see it. So it is read at once, and sent once somebody is there. */
    fun sendClipboard(context: Context) {
        val picture = Copies.picture(context)
        val clip = context.getSystemService(ClipboardManager::class.java).primaryClip
        val text = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()
        if (picture == null && text.isNullOrEmpty()) return toast(say("The clipboard is empty"))
        scope.launch(Dispatchers.IO) {
            awake()
            when {
                _state.value.online.isEmpty() -> toast(say("No device is reachable right now"))
                picture != null -> toast(if (Copies.send(this@Wunoo.context, picture)) sentTo() else say("That picture cannot be sent"))
                text != null -> {
                    broadcast(Msg.Clipboard(text.take(MAX_CLIPBOARD)))
                    toast(sentTo())
                }
            }
        }
    }

    private fun sentTo() = _state.value.online.singleOrNull().let { one ->
        if (one != null) say("Sent to {}'s clipboard", one.name) else say("Sent to the clipboard of your devices")
    }

    fun copy(kind: String, wide: Int, high: Int, picture: ByteArray, glimpse: ByteArray) =
        (node?.copy(kind, wide.toUInt(), high.toUInt(), picture, glimpse) ?: 0u) > 0u

    /** What was copied on another device. Waits for it. */
    fun copied(peer: String, name: ByteArray, patience: UInt) = running().copied(peer, name, patience)

    // Files that are read where they are

    private fun running() = checkNotNull(node) { "not running" }

    /** The other devices may look through the files here, if that is allowed now. */
    fun share() {
        if (Folders.allowed()) node?.shareFolder(Folders.root, Folders, _state.value.letsChange) else node?.shareNothing()
    }

    /** Goes on through the internet where the other devices are not near, if one of them has a way in. */
    fun setFromAnywhere(on: Boolean) {
        prefs.edit().putBoolean("fromAnywhere", on).apply()
        _state.update { it.copy(fromAnywhere = on) }
        node?.setAway(on)
    }

    fun setLetsChange(on: Boolean) {
        prefs.edit().putBoolean("letsChange", on).apply()
        _state.update { it.copy(letsChange = on) }
        share()
    }

    fun emptyBin() {
        scope.launch(Dispatchers.IO) {
            runCatching { Folders.emptyBin() }
            if (Folders.bin.value.isNotEmpty()) toast(say("Not everything could be deleted"))
        }
    }

    fun putBack(b: Folders.Binned) {
        scope.launch(Dispatchers.IO) {
            val done = runCatching { Folders.putBack(b) }.getOrDefault(false)
            toast(if (done) say("{} is back", b.name) else say("{} cannot be put back", b.name))
            if (!done) Folders.lookIntoBin()
        }
    }

    /** What is at [path] of that device, or what is called [find] below it. */
    fun look(peer: String, path: String, find: String, patience: UInt) = running().lookNow(peer, path, find, patience)

    fun open(peer: String, path: String): FarFile = running().openNow(peer, path)

    /** To write into a file that is there. */
    fun write(peer: String, path: String): FarWriter = running().writeNow(peer, path)

    /** Makes a folder there, or an empty file. False if something is called so already. */
    fun make(peer: String, path: String, folder: Boolean, patience: UInt) = running().makeNow(peer, path, folder, patience)

    /** Gives it another place there. False if something is called so already. */
    fun move(peer: String, path: String, to: String, patience: UInt) = running().moveNow(peer, path, to, patience)

    /** That device makes a copy of a file. False if something is called so there. */
    fun copy(peer: String, path: String, to: String, modifiedMs: ULong?, patience: UInt) = running().copyNow(peer, path, to, modifiedMs, patience)

    /** Puts it into the bin of that device. */
    fun bin(peer: String, path: String, patience: UInt) = running().binNow(peer, path, patience)

    /** Takes out all that is in that file. */
    fun empty(peer: String, path: String, patience: UInt) = running().emptyNow(peer, path, patience)

    /** A small picture of what is in a file, or nothing. */
    fun small(peer: String, path: String, side: Int, patience: UInt) = running().smallNow(peer, path, side.toUInt(), patience)

    fun setCoverColors(on: Boolean) {
        prefs.edit().putBoolean("coverColors", on).apply()
        _state.update { it.copy(coverColors = on) }
    }

    fun setShowNews(on: Boolean) {
        prefs.edit().putBoolean("news", on).apply()
        _state.update { it.copy(showNews = on) }
        News.set(context, on)
    }

    fun setSyncClipboard(on: Boolean) {
        prefs.edit().putBoolean("clipboard", on).apply()
        _state.update { it.copy(syncClipboard = on) }
    }

    // Pairing

    fun pairWithLink(link: String) = pairing { it.pairWithLink(link) }
    fun pairAddress(address: String) = pairing { it.pairAddress(address) }
    fun pairNearby(id: String) = pairing { it.pair(id) }

    private fun pairing(block: (Node) -> Unit) {
        _state.update { it.copy(pairing = true, pairError = null) }
        scope.launch {
            // The app may have been opened by the code itself, before the node is up.
            repeat(50) { if (node == null) delay(100) }
            try {
                node?.let(block)
            } catch (e: WunooException) {
                _state.update { it.copy(pairing = false, pairError = e.message?.replaceFirstChar(Char::uppercase)) }
            }
        }
    }

    /** For another device to scan. Whoever shows it closes it again. */
    fun pairLink(): String? = node?.createPairLink()
    fun closePairLink() { node?.closePairLink() }

    fun confirmCode(matches: Boolean) {
        val c = _state.value.code ?: return
        node?.pairConfirm(c.peer, matches)
        _state.update { it.copy(code = if (matches) c.copy(waiting = true) else null, pairing = matches) }
    }

    fun unpair(id: String) {
        node?.unpair(id)
        Visits.forget(context, id)
        LinkService.update(context)
    }

    fun select(id: String) = _state.update { it.copy(selected = id) }

    fun setName(name: String) {
        val n = name.trim().ifEmpty { return }
        prefs.edit().putString("name", n).apply()
        _state.update { it.copy(name = n) }
        node?.setName(n)
    }

    fun setHere(players: List<Player>) {
        _state.update { it.copy(here = players) }
        broadcast(Msg.Media(players.map(Media::now)))
    }

    fun toast(text: String) {
        _state.update { it.copy(toast = text) }
        scope.launch {
            // The app may not be on screen; a system toast is visible either way.
            // It may also be just coming back, and then once is enough.
            if (!MainActivity.visible) delay(400)
            if (!MainActivity.visible) Notices.systemToast(context, text)
            delay(5000)
            _state.update { if (it.toast == text) it.copy(toast = null) else it }
        }
    }

    // Incoming

    private fun handle(e: Event) {
        when (e) {
            is Event.Peers -> {
                val before = _state.value.paired
                _state.update { it.copy(peers = e.peers) }
                // Removed here or there. Nothing of it may stay in the shade.
                val left = _state.value.paired
                before.filter { b -> left.none { it.id == b.id } }.forEach {
                    News.unpaired(context, it.id)
                    Keep.unpaired(context, it.id)
                }
                Near.look(context, false)
                LinkService.update(context)
                ShareTargets.update(context, _state.value)
            }
            // Only a computer has a way in.
            is Event.Door -> {}
            is Event.Joined -> toast(say("{} joined your devices, through {}", e.name, e.through))
            is Event.Connected -> {
                connected.tryEmit(e.peer)
                PhoneState.send(e.peer)
                Reception.send(e.peer)
                // Before a call, as that may want to move.
                Bluetooth.send(context, e.peer)
                Near.tell(context, e.peer)
                Calls.send(e.peer)
                if (looking || glancing && state.value.peers.none { it.id == e.peer && it.outside }) send(Msg.PhotosAsk, e.peer)
                // It may have changed, or its answer got lost.
                _state.update { s ->
                    // Also one that was away when the others began to look.
                    val new = s.search?.takeIf { it.find.isNotEmpty() && e.peer !in it.all } ?: return@update s
                    s.copy(search = new.copy(all = new.all + (e.peer to WunooState.Folder(e.peer, "", new.find))))
                }
                listOfNotNull(_state.value.folder?.takeIf { it.on == e.peer }, _state.value.search?.all?.get(e.peer)).forEach { f ->
                    send(Msg.FolderAsk(f.path, f.find), e.peer)
                    f.previews.filterValues { it == null }.keys.forEach { send(Msg.PreviewAsk(it), e.peer) }
                }
                send(Msg.Volume(Loudness.now(context).toUByte()), e.peer)
                send(Msg.Media(_state.value.here.map(Media::now)), e.peer)
                Abilities.send(e.peer)
                PhoneListener.sendCurrent(e.peer)
                News.again(context, e.peer)
                News.connected(context, e.peer)
            }
            is Event.Disconnected -> {
                _state.update { it.copy(there = it.there - e.peer, volumes = it.volumes - e.peer, abilities = it.abilities - e.peer, photos = it.photos - e.peer) }
                Photos.gone(context, e.peer)
                News.disconnected(context, e.peer)
                passing.remove(e.peer)
                Screens.lost(context, e.peer)
                Visits.lost(context, e.peer)
                Cameras.lost(context, e.peer)
                Microphones.lost(context, e.peer)
                Talks.lost(e.peer)
                Ringer.stop(context, e.peer)
            }
            is Event.PairCode -> {
                _state.update { it.copy(code = WunooState.PairCode(e.peer, e.name, e.code), pairing = true) }
                if (!MainActivity.visible) Notices.pairRequest(context, e.name, e.code)
            }
            is Event.PairFinished -> {
                Notices.cancelPairRequest(context)
                _state.update {
                    it.copy(
                        code = null,
                        pairing = false,
                        pairError = if (e.ok) null else e.reason.replaceFirstChar(Char::uppercase),
                        selected = if (e.ok) e.peer else it.selected,
                    )
                }
                if (e.ok) {
                    toast(say("Paired with {}", e.name))
                    // It may have been one of our devices before.
                    Visits.forget(context, e.peer)
                }
                LinkService.update(context)
            }
            is Event.Transfer -> onTransfer(e.update)
            is Event.Message -> onMessage(e.peer, e.msg)
        }
    }

    private fun onTransfer(u: TransferUpdate) {
        // Nobody has to watch those.
        if (u.photos) return Keep.moved(context, u)
        val new = _state.value.transfers.none { it.id == u.id }
        if (new && !u.outgoing && u.state == TransferState.ACTIVE) cross(Goods.Files, u.peer, null)
        _state.update { s ->
            val i = s.transfers.indexOfFirst { it.id == u.id }
            val list = if (i < 0) listOf(u) + s.transfers else s.transfers.toMutableList().also { it[i] = u }
            s.copy(transfers = list.take(50))
        }
        Notices.transfer(context, u, nameOf(u.peer))
    }

    /** Does something with [device]. What is only for its owner, they have to prove on [from] first. */
    fun act(from: Activity, device: String, a: Ability, over: () -> Unit = {}) {
        if (a.prove) return Abilities.prove(from, "${a.name} ${nameOf(device)}", { act(device, a) }, over)
        act(device, a)
        over()
    }

    fun act(device: String, a: Ability) {
        if (!send(Msg.Do(a.id), device)) toast(say("{} is not reachable right now", nameOf(device)))
    }

    fun nameOf(peer: String) = _state.value.peers.find { it.id == peer }?.name ?: say("the other device")

    private fun onMessage(peer: String, msg: Msg) {
        when (msg) {
            is Msg.ScreenHands -> Screens.onHands(peer, msg.id, msg.on)
            is Msg.ScreenHandsAsk -> Screens.onHandsAsk(context, peer, msg.id)
            is Msg.Beside -> Visits.onBeside(context, peer, msg.side)
            is Msg.Visit -> Visits.onVisit(context, peer, msg.id)
            is Msg.VisitEnd -> Visits.onEnd(context, peer, msg.id)
            is Msg.ScreenSound -> Screens.onSound(context, peer, msg.id, msg.may, msg.on)
            is Msg.ScreenSoundAsk -> Screens.onSoundAsk(context, peer, msg.id, msg.on)
            is Msg.Clipboard -> if (_state.value.syncClipboard) {
                _state.update { it.copy(copied = null) }
                setClipboard(msg.text)
            }
            is Msg.Copied -> if (_state.value.syncClipboard) {
                _state.update { s -> s.copy(copied = s.copied?.takeIf { it.id == msg.of }) }
                Copies.take(context, peer, msg)
            }
            is Msg.CopiedFiles -> if (_state.value.syncClipboard) _state.update { s ->
                // What was copied on another device since then counts for more.
                if (msg.earlier && s.copied != null && s.copied.on != peer) s
                else s.copy(copied = WunooState.Copied(peer, msg.id, msg.name, msg.count.toInt()))
            }
            is Msg.Media -> _state.update {
                it.copy(there = it.there + (peer to WunooState.Remote(msg.players, Media.clock())))
            }
            is Msg.MediaCommand -> Media.control(msg.player, msg.action)
            is Msg.Volume -> _state.update { it.copy(volumes = it.volumes + (peer to msg.percent.toInt())) }
            is Msg.FolderAsk -> scope.launch(Dispatchers.IO) { Folders.answer(peer, msg.path, msg.find) }
            is Msg.PreviewAsk -> scope.launch(Folders.few) { Folders.preview(peer, msg.path) }
            is Msg.Preview -> _state.update { s ->
                s.inFolders(peer) { f -> if (msg.path in f.previews) f.copy(previews = f.previews + (msg.path to msg.image)) else f }
            }
            is Msg.FileWant -> scope.launch(Dispatchers.IO) { Folders.send(peer, msg.path) }
            is Msg.Folder -> _state.update { s ->
                // Only the answer to the last question counts.
                val phone = s.peers.find { it.id == peer }?.kind in listOf(DeviceKind.PHONE, DeviceKind.TABLET)
                val problem = when {
                    msg.allowed -> msg.error
                    phone -> say("Allow \"All files\" in Wunoo's settings on {} first", nameOf(peer))
                    else -> say("Choose a folder to share in Wunoo's settings on {} first", nameOf(peer))
                }
                s.inFolders(peer) { f ->
                    if (f.path == msg.path && f.find == msg.find) f.copy(entries = msg.entries, more = msg.more, problem = problem) else f
                }
            }
            Msg.PhotosAsk -> Photos.ask(context, peer)
            is Msg.PhotosKeep -> Keep.asked(context, peer, msg.on)
            is Msg.PhotoWant -> scope.launch(Dispatchers.IO) { Photos.send(context, peer, msg.id) }
            is Msg.Photos -> _state.update { it.copy(photos = it.photos + (peer to msg.photos.takeIf { msg.allowed })) }
            is Msg.BluetoothAsk -> Bluetooth.ask(context, peer)
            is Msg.CallSound -> if (msg.phone != node?.id()) Talks.onSound(peer, msg) else _state.update {
                // The one that lets go may speak after the one that took over.
                if (msg.here) it.copy(callSound = peer, callAt = msg.at.ifEmpty { null }) else if (it.callSound == peer) it.copy(callSound = null, callAt = null) else it
            }
            is Msg.SetVolume -> Loudness.set(context, msg.percent.toInt())
            is Msg.Handoff -> {
                val to = passing.remove(peer)?.takeIf { Media.clock() - it.second < 20_000 }?.first
                if (to != null) passOn(peer, to, msg.item.copy(from = nameOf(peer))) else Opener.receive(context, peer, msg.item)
            }
            is Msg.HandoffRequest -> {
                val here = _state.value.here
                val p = here.find { it.id == msg.player } ?: here.find { it.playing } ?: here.firstOrNull()
                if (p == null) send(Msg.Problem(say("Nothing is playing on {}", _state.value.name)), peer) else give(Media.now(p), peer)
            }
            is Msg.HandoffResult -> {
                val via = passed[msg.id]?.takeIf { it.to == peer }
                if (via != null) {
                    passed.remove(msg.id)
                    toast(
                        if (msg.ok) say("Continuing {} on {}", via.title, nameOf(peer)).replace("  ", " ")
                        else msg.detail.ifEmpty { say("{} could not open it", nameOf(peer)) },
                    )
                    if (!msg.ok) crossBack(via.from, via.to)
                    // Lets the first device pause.
                    send(msg, via.from)
                    return
                }
                val player = synchronized(leaving) { leaving.remove(msg.id) }
                _state.update { it.copy(moving = null) }
                if (msg.ok) player?.let { Media.control(it, MediaAction.Pause) }
                else {
                    toast(msg.detail.ifEmpty { say("{} could not open it", nameOf(peer)) })
                    crossBack(null, peer)
                }
            }
            is Msg.NewsAsk -> News.onAsk(peer, msg.on)
            is Msg.NotificationPosted -> News.onPosted(context, peer, msg.n)
            is Msg.NotificationRemoved -> News.onRemoved(context, peer, msg.key)
            is Msg.ReplyDone -> News.onReplyDone(context, peer, msg)
            is Msg.Call -> {
                Talks.onCall(peer, msg)
                News.onCall(context, peer, msg)
            }
            is Msg.CallWays -> Talks.onWays(peer, msg.phones)
            is Msg.CallCarried -> Talks.onCarried(peer, msg)
            is Msg.CallCarryEnd -> Talks.onEnd(peer, msg)
            is Msg.CallOffer -> Talks.onOffer(context, peer, msg.phone)
            // They are told of its calls anyway.
            is Msg.CallGuest -> send(Msg.CallGuestMay(msg.id, _state.value.paired.any { it.id == msg.who }), peer)
            is Msg.NotificationAct -> PhoneListener.act(context, peer, msg.key, msg.action, msg.text)
            is Msg.NotificationDismiss -> PhoneListener.dismiss(msg.key)
            is Msg.SendSms -> Calls.sendSms(context, peer, msg.number, msg.text)
            is Msg.CallDial -> Calls.dial(context, peer, msg.number)
            Msg.CallAnswer -> Calls.answer(context, peer)
            Msg.CallEnd -> Calls.end(context, peer)
            Msg.CallSilence -> Calls.silence(context)
            is Msg.ContactsQuery -> scope.launch(Dispatchers.IO) { Calls.contacts(context, peer, msg.id, msg.query) }
            is Msg.Abilities -> _state.update { it.copy(abilities = it.abilities + (peer to msg.list.take(MAX_ABILITIES))) }
            is Msg.Shares -> _state.update { it.copy(lends = if (msg.files) it.lends + (peer to msg.changes) else it.lends - peer) }
            is Msg.Do -> Abilities.act(context, peer, msg.id)
            is Msg.Ring -> if (msg.on) Ringer.start(context, peer, nameOf(peer)) else Ringer.stop(context, peer)
            is Msg.ScreenAsk -> Screens.onAsk(context, peer, msg.id, Sees(msg.hevc, msg.halves))
            is Msg.CameraAsk -> Cameras.onAsk(context, Cameras.Request(msg.id, peer, Sees(msg.hevc, msg.halves), msg.app))
            is Msg.MicAsk -> Microphones.onAsk(context, Microphones.Request(msg.id, peer, msg.app))
            is Msg.ScreenOffer -> Screens.onOffer(context, peer, msg.id, msg.monitor)
            is Msg.ScreenEnd -> {
                // About any of them.
                Cameras.onEnd(context, peer, msg.id)
                Microphones.onEnd(context, peer, msg.id)
                Screens.onEnd(context, peer, msg.id, msg.reason)
                Along.onEnd(context, peer, msg.id, msg.reason)
            }
            is Msg.PlayAlong -> Along.onAsk(context, peer, msg.id)
            is Msg.PlaysAlong -> Along.onReady(context, peer, msg.id)
            is Msg.Problem -> {
                // Something was to come from there, and does not.
                crossBack(peer, passing.remove(peer)?.first)
                toast(msg.text)
            }
            else -> {}
        }
    }

    private fun setClipboard(text: String) {
        val clip = ClipData.newPlainText("Wunoo", text)
        // Keeps the content out of the preview that Android shows on screen.
        if (Build.VERSION.SDK_INT >= 33) {
            clip.description.extras = PersistableBundle().apply {
                putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true)
            }
        }
        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
    }

    private const val MAX_CLIPBOARD = 500_000
    private const val MAX_ABILITIES = 40
}

val TransferUpdate.finished
    get() = state == TransferState.DONE || state == TransferState.FAILED || state == TransferState.CANCELLED
val TransferUpdate.outgoing get() = direction == Direction.OUTGOING
