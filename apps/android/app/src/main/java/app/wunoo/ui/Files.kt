package app.wunoo.ui

import app.wunoo.say
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyListScope
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalFocusManager
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import android.text.format.Formatter
import app.wunoo.Files
import app.wunoo.HERE
import app.wunoo.mine
import app.wunoo.R
import app.wunoo.Wunoo
import app.wunoo.WunooState
import app.wunoo.device.Folders
import app.wunoo.device.Received
import app.wunoo.finished
import app.wunoo.isOnline
import app.wunoo.outgoing
import uniffi.wunoo.Entry
import uniffi.wunoo.Photo
import uniffi.wunoo.TransferState
import uniffi.wunoo.TransferUpdate
import kotlin.math.roundToInt

@Composable
fun FilesScreen(s: WunooState, modifier: Modifier = Modifier) {
    s.folder?.takeIf { f -> s.paired.any { it.id == f.on } }?.let { return Browser(it, s.online.none { d -> d.id == it.on }, s.lends[it.on], modifier) }
    s.search?.let { return Everywhere(it, s, modifier) }
    val p = palette
    val context = LocalContext.current
    val send = { uris: List<Uri> -> Files.send(context, uris, null) }
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(), send)
    val files = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments(), send)
    val only = s.paired.singleOrNull()
    LaunchedEffect(Unit) { Wunoo.lookAtPhotos() }
    val bin by Folders.bin.collectAsState()
    LaunchedEffect(Unit) { withContext(Dispatchers.IO) { runCatching { Folders.lookIntoBin() } } }
    val latest = latestPhotos(s)

    val roomy = roomy
    val begin: LazyListScope.() -> Unit = {
        item {
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(28.dp)).background(p.idle).then(p.rim(p.edge, RoundedCornerShape(28.dp))).padding(20.dp)) {
                Txt(if (only != null) say("Send to {}", only.name) else say("Send to any device"), style = Type.title, color = p.onIdle)
                Txt(
                    when {
                        only != null && !only.isOnline -> say("It waits until {} is back.", only.name)
                        else -> say("Or use Share, then Wunoo, in any app.")
                    },
                    color = p.onIdle,
                )
                Spacer(Modifier.height(18.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Pill(say("Photos"), Modifier.weight(1f), p.onIdle, p.idle) {
                        photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo))
                    }
                    Pill(say("Files"), Modifier.weight(1f), p.onIdle.copy(alpha = .12f), p.onIdle) { files.launch(arrayOf("*/*")) }
                }
            }
        }
        s.copied?.takeIf { c -> s.online.any { it.id == c.on } }?.let { c ->
            item(key = "copied") {
                Row(
                    Modifier.animateItem().fillMaxWidth().padding(top = 6.dp).clip(RoundedCornerShape(24.dp)).background(p.surface).then(p.rim(p.edge, RoundedCornerShape(24.dp))).padding(18.dp, 8.dp, 8.dp, 8.dp),
                    Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Txt(c.all, style = Type.strong, lines = 1)
                        Txt(say("Copied on {}. Any app that lets you choose a file has it, too.", Wunoo.nameOf(c.on)), style = Type.small, color = p.muted)
                    }
                    Pill(say("Get it"), fill = p.here, ink = p.onHere) { Wunoo.fetch(c) }
                }
            }
        }
        if (s.online.isNotEmpty()) item {
            Pill(say("Find on all devices"), Modifier.fillMaxWidth().padding(top = 10.dp), p.here, p.onHere, R.drawable.ic_search) { Wunoo.findEverywhere("") }
            val gap = Arrangement.spacedBy(8.dp)
            val names = @Composable {
                Txt(say("Look through"), Modifier.padding(start = 8.dp), color = p.muted)
                for (d in s.online) Pill(d.name, fill = p.surface) { Wunoo.browse(d.id) }
            }
            // A mouse does not push a row aside, so there all of them are seen.
            if (roomy) FlowRow(Modifier.fillMaxWidth().padding(top = 10.dp), gap, gap, itemVerticalAlignment = Alignment.CenterVertically) { names() }
            else Row(Modifier.fillMaxWidth().padding(top = 10.dp).horizontalScroll(rememberScrollState()), gap, Alignment.CenterVertically) { names() }
        }
    }
    val come: LazyListScope.() -> Unit = {
        if (latest.isNotEmpty()) item {
            Txt(titleOf(s, latest), Modifier.padding(start = 8.dp, top = 16.dp, bottom = 10.dp), Type.title, lines = 1)
            LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                items(latest, key = { it.first + it.second.id }) { (on, photo) -> Shot(on, photo, Modifier.size(112.dp)) }
            }
        }
        if (s.transfers.isEmpty()) {
            item { Txt(say("Files you receive are saved in Downloads, in the Wunoo folder."), Modifier.padding(20.dp), color = p.muted) }
        } else {
            item {
                // With large letters the button goes below the word.
                FlowRow(
                    Modifier.fillMaxWidth().padding(start = 8.dp, top = 16.dp), Arrangement.SpaceBetween,
                    itemVerticalAlignment = Alignment.CenterVertically,
                ) {
                    Txt(say("Transfers"), Modifier.padding(end = 12.dp), Type.title)
                    if (s.transfers.any { it.finished }) Pill(say("Clear finished")) { Wunoo.clearTransfers() }
                }
            }
            items(s.transfers, key = { it.id }) { Box(Modifier.animateItem()) { Transfer(it) } }
        }
        if (bin.isNotEmpty()) {
            item { Bin(bin) }
            items(bin, key = { it.at.path }) { Box(Modifier.animateItem()) { Deleted(it) } }
        }
    }
    val between = Arrangement.spacedBy(4.dp)
    // What one does on one side, and what has come on the other.
    if (roomy) Row(modifier.fillMaxSize().padding(horizontal = 12.dp), Arrangement.spacedBy(28.dp)) {
        LazyColumn(Modifier.weight(2f), verticalArrangement = between, content = begin)
        LazyColumn(Modifier.weight(3f), verticalArrangement = between, content = come)
    } else LazyColumn(modifier.fillMaxSize().padding(horizontal = 12.dp), verticalArrangement = between) {
        begin()
        come()
    }
}

/** What was taken last, and on which phone. */
@Composable
private fun latestPhotos(s: WunooState) = remember(s.photos) {
    s.photos.flatMap { (on, all) -> all.orEmpty().map { on to it } }.sortedByDescending { it.second.takenMs }.take(24)
}

private fun titleOf(s: WunooState, latest: List<Pair<String, Photo>>): String {
    val on = latest.map { it.first }.distinct().singleOrNull()
    return say("Latest photos on {}", s.paired.find { it.id == on }?.name ?: say("your phones"))
}

@Composable
private fun Shot(on: String, photo: Photo, modifier: Modifier) {
    val image = remember(photo.thumb) { BitmapFactory.decodeByteArray(photo.thumb, 0, photo.thumb.size)?.asImageBitmap() }
    if (image != null) Image(
        image, say("Get {}", photo.name),
        modifier.clip(RoundedCornerShape(18.dp)).clickable(role = Role.Button) { Wunoo.fetchPhoto(on, photo) },
        contentScale = ContentScale.Crop,
    )
}

/** The newest of them for the first page of a large screen, where there would be nothing else. */
@Composable
fun Shots(s: WunooState) {
    LaunchedEffect(Unit) { Wunoo.glanceAtPhotos() }
    val latest = latestPhotos(s)
    if (latest.isEmpty()) return
    Column(Modifier.fillMaxWidth().padding(top = 18.dp), Arrangement.spacedBy(8.dp)) {
        Row(Modifier.fillMaxWidth().padding(start = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Txt(titleOf(s, latest), Modifier.weight(1f), Type.title, lines = 1)
            Round(R.drawable.ic_close, say("Do not show photos here"), palette.muted) { Wunoo.setPhotosFirst(false) }
        }
        for (row in latest.take(8).chunked(4)) Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
            for ((on, photo) in row) Shot(on, photo, Modifier.weight(1f).aspectRatio(1f))
            repeat(4 - row.size) { Spacer(Modifier.weight(1f)) }
        }
    }
}

/** Not so wide that a name and what can be done with it are far apart. */
private fun Modifier.list() = fillMaxSize().wrapContentWidth().widthIn(max = 840.dp).padding(horizontal = 12.dp)

/** A folder on another device. If it lends its files they can be opened where they are, and with [changes] also be changed there. */
@Composable
private fun Browser(f: WunooState.Folder, away: Boolean, changes: Boolean?, modifier: Modifier) {
    val p = palette
    val lends = changes != null
    val context = LocalContext.current
    val name = f.path.substringAfterLast('/')
    val cut = f.more && f.find.isEmpty()
    // Starts empty in every folder, and when a search ends.
    var typed by remember(f.on, f.path, f.find.isEmpty()) { mutableStateOf(f.find) }
    val focus = LocalFocusManager.current
    LaunchedEffect(typed) {
        delay(350)
        Wunoo.findInFolder(typed)
    }
    BackHandler { Wunoo.browseUp() }
    Column(modifier.list()) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Round(R.drawable.ic_back, if (f.find.isNotEmpty()) say("End the search") else if (name.isEmpty()) say("Back to files") else say("Up one folder"), p.ink) { Wunoo.browseUp() }
            Column(Modifier.weight(1f).padding(start = 4.dp)) {
                Txt(name.ifEmpty { Wunoo.nameOf(f.on) }, style = Type.title, lines = 1)
                if (name.isNotEmpty()) Txt(if (cut) say("Too much to show it all") else say("On {}", Wunoo.nameOf(f.on)), style = Type.small, color = p.muted, lines = 1)
            }
            Pill(say("Done")) { Wunoo.stopBrowsing() }
        }
        Field(typed, say("Find a file or folder"), Modifier.fillMaxWidth().padding(top = 8.dp), onDone = { focus.clearFocus(); Wunoo.findInFolder(typed) }) { typed = it }
        if (lends && !away && name.isEmpty() && f.find.isEmpty()) Row(
            Modifier.fillMaxWidth().padding(top = 8.dp).clip(RoundedCornerShape(24.dp)).background(p.surface).then(p.rim(p.edge, RoundedCornerShape(24.dp))).padding(18.dp, 8.dp, 8.dp, 8.dp),
            Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Txt(say("Also in the app Files"), style = Type.strong)
                Txt(if (changes == true) say("And wherever an app lets you choose a file, or where to save one.") else say("And wherever an app lets you choose a file."), style = Type.small, color = p.muted)
            }
            Pill(say("Open there"), fill = p.here, ink = p.onHere) { Wunoo.showInFiles(f.on) }
        }
        val hint = when {
            f.entries == null && away -> say("{} is out of reach.", Wunoo.nameOf(f.on))
            f.problem != null -> "${f.problem}."
            f.entries == null -> if (f.find.isEmpty()) say("Opening") else say("Looking")
            f.entries.isEmpty() && f.find.isNotEmpty() -> say("No file or folder has “{}” in its name.", f.find)
            f.more && f.find.isNotEmpty() -> say("There is more like this. Add a word to narrow it down.")
            f.entries.isEmpty() -> say("This folder is empty.")
            else -> null
        }
        if (hint != null) Txt(hint, Modifier.padding(12.dp, 20.dp), color = p.muted)
        LazyColumn(Modifier.weight(1f).padding(top = 8.dp)) {
            items(f.entries.orEmpty(), key = { it.name }) { Item(f, it, lends) }
        }
    }
}

/** Something in a folder of another device, or found there. Then [on] says where. */
@Composable
private fun Item(f: WunooState.Folder, e: Entry, lends: Boolean, on: String = "") {
    val p = palette
    val here = f.on == HERE
    val context = LocalContext.current
    LaunchedEffect(e.name, f.path) { Wunoo.preview(f, e) }
    val bytes = f.previews[f.full(e)]
    val image = remember(bytes) { bytes?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }?.asImageBitmap() }
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp))
            .clickable(onClickLabel = if (e.folder || lends || here) say("Open") else say("Get it"), role = Role.Button) { Wunoo.browseInto(f, e) }.padding(8.dp),
        Arrangement.spacedBy(14.dp), Alignment.CenterVertically,
    ) {
        Box(Modifier.size(44.dp).clip(RoundedCornerShape(14.dp)).background(if (e.folder) p.idle else p.surface), Alignment.Center) {
            if (image != null) Image(image, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            else Icon(painterResource(if (e.folder) R.drawable.ic_files else R.drawable.ic_file), null, Modifier.size(20.dp), if (e.folder) p.onIdle else p.muted)
        }
        val size = if (e.folder) "" else Formatter.formatShortFileSize(context, e.size.toLong())
        Column(Modifier.weight(1f)) {
            val within = e.name.substringBeforeLast('/', "")
            Txt(e.name.substringAfterLast('/'), lines = 2)
            val where = when {
                here -> if (within.isEmpty()) say("On this {}", mine) else say("On this {}, in {}", mine, within)
                on.isEmpty() -> if (within.isEmpty()) "" else say("In {}", within)
                within.isEmpty() -> say("On {}", on)
                else -> say("On {}, in {}", on, within)
            }
            val about = listOf(where, if (lends || here) size else "").filter { it.isNotEmpty() }
            if (about.isNotEmpty()) Txt(about.joinToString(", "), style = Type.small, color = p.muted, lines = if (on.isEmpty()) 1 else 2)
        }
        when {
            e.folder || here -> {}
            lends -> Round(R.drawable.ic_down, say("Get a copy of {}", e.name.substringAfterLast('/')), p.ink) { Wunoo.fetch(f, e) }
            else -> Txt(size, style = Type.small, color = p.muted)
        }
    }
}

/** Looks on all devices at once. Nobody has to know where something is. */
@Composable
private fun Everywhere(q: WunooState.Search, s: WunooState, modifier: Modifier) {
    val p = palette
    var typed by remember { mutableStateOf(q.find) }
    val focus = LocalFocusManager.current
    val field = remember { FocusRequester() }
    LaunchedEffect(Unit) { if (q.find.isEmpty()) field.requestFocus() }
    LaunchedEffect(typed) {
        // All of them look, so it waits until somebody has typed a bit more.
        delay(600)
        Wunoo.findEverywhere(typed)
    }
    BackHandler { Wunoo.browseUp() }
    fun name(id: String) = s.paired.find { it.id == id }?.name ?: Wunoo.nameOf(id)
    val here = q.all[HERE]
    val waits = q.all.values.filter { f -> f.entries == null && s.online.any { it.id == f.on } }.map { name(it.on) }
    val closed = q.all.values.filter { it.problem != null }.map { name(it.on) }
    Column(modifier.list()) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Round(R.drawable.ic_back, say("Back to files"), p.ink) { Wunoo.browseUp() }
            Txt(say("On all your devices"), Modifier.weight(1f).padding(start = 4.dp), Type.title, lines = 1, fits = true)
            Pill(say("Done")) { Wunoo.stopBrowsing() }
        }
        Field(typed, say("Find a file or folder"), Modifier.fillMaxWidth().padding(top = 8.dp).focusRequester(field), onDone = { focus.clearFocus(); Wunoo.findEverywhere(typed) }) { typed = it }
        val hint = when {
            q.find.isEmpty() -> say("Type a part of its name. This {} and your other devices each look through their own files.", mine)
            waits.isNotEmpty() -> say("Still looking on {}.", waits.joinToString(", "))
            here != null && here.entries == null -> say("Still looking on this {}.", mine)
            q.found.isEmpty() -> say("No file or folder has “{}” in its name.", q.find)
            q.all.values.any { it.more } -> say("There is more like this. Add a word to narrow it down.")
            else -> null
        }
        if (hint != null) Txt(hint, Modifier.padding(12.dp, 20.dp, 12.dp, 4.dp), color = p.muted)
        if (closed.isNotEmpty()) Txt(say("Nobody may look through the files on {}.", closed.joinToString(", ")), Modifier.padding(12.dp, 8.dp), Type.small, p.muted)
        if (q.find.isNotEmpty() && here == null) Txt(say("Allow “All files” in Settings to look on this {} too.", mine), Modifier.padding(12.dp, 8.dp), Type.small, p.muted)
        LazyColumn(Modifier.weight(1f).padding(top = 8.dp)) {
            items(q.found, key = { it.first.on + "/" + it.second.name }) { (f, e) -> Item(f, e, f.on in s.lends, name(f.on)) }
        }
    }
}

/** What it is about, and how to be rid of it. */
@Composable
private fun Bin(all: List<Folders.Binned>) {
    val p = palette
    val context = LocalContext.current
    var size by remember { mutableStateOf<Long?>(null) }
    LaunchedEffect(all) {
        // There may be many at once.
        delay(300)
        size = withContext(Dispatchers.IO) { runCatching { Folders.sizeOfBin() }.getOrNull() }
    }
    // Nobody empties it by a tap that was meant for something else.
    var sure by remember { mutableStateOf(false) }
    LaunchedEffect(sure) {
        delay(5000)
        sure = false
    }
    Row(Modifier.fillMaxWidth().padding(start = 8.dp, top = 16.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Txt(say("In the bin"), style = Type.title)
            val takes = size?.let { " " + say("It takes up {}.", Formatter.formatShortFileSize(context, it)) }.orEmpty()
            Txt(say("Your other devices deleted this here.") + takes, style = Type.small, color = p.muted)
        }
        Pill(if (sure) say("For good?") else say("Empty"), fill = p.surface, ink = p.danger) { if (sure) Wunoo.emptyBin(); sure = !sure }
    }
}

/** Something in the bin of this phone. */
@Composable
private fun Deleted(b: Folders.Binned) {
    val p = palette
    val days = ((b.until - System.currentTimeMillis() / 1000) / (24 * 3600f)).roundToInt()
    val left = when {
        days < 1 -> say("Goes for good today")
        days == 1 -> say("Goes for good tomorrow")
        else -> say("Goes for good in {} days", days)
    }
    Row(Modifier.fillMaxWidth().padding(8.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
        Box(Modifier.size(44.dp).clip(RoundedCornerShape(14.dp)).background(p.surface), Alignment.Center) {
            Icon(painterResource(if (b.folder) R.drawable.ic_files else R.drawable.ic_file), null, Modifier.size(20.dp), p.muted)
        }
        Column(Modifier.weight(1f)) {
            Txt(b.name, lines = 1)
            Txt(if (b.from.isEmpty()) left else say("{}. Was in {}", left, b.from), style = Type.small, color = p.muted, lines = 2)
        }
        Pill(say("Put back"), fill = p.surface) { Wunoo.putBack(b) }
    }
}

@Composable
private fun Transfer(t: TransferUpdate) {
    val p = palette
    val context = LocalContext.current
    val name = Wunoo.nameOf(t.peer)
    fun size(b: ULong) = Formatter.formatShortFileSize(context, b.toLong())
    val came = remember(t.saved) { if (t.saved.isEmpty()) null else Received(t.saved) }
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(18.dp))
            .then(if (came == null) Modifier else Modifier.clickable { came.open(context) }).padding(8.dp),
        Arrangement.spacedBy(14.dp),
        Alignment.CenterVertically,
    ) {
        // The colour of the device it is going to.
        val fill = if (t.outgoing) p.there else p.here
        Box(Modifier.size(44.dp).clip(RoundedCornerShape(14.dp)).background(fill), Alignment.Center) {
            Icon(
                painterResource(if (t.outgoing) R.drawable.ic_up else R.drawable.ic_down), null,
                Modifier.size(20.dp), if (t.outgoing) p.onThere else p.onHere,
            )
        }
        Column(Modifier.weight(1f), Arrangement.spacedBy(4.dp)) {
            Txt(t.title, style = Type.strong, lines = 1)
            if (!t.finished) {
                Box(Modifier.fillMaxWidth().height(6.dp).clip(CircleShape).background(if (p.strong) p.raised else p.line)) {
                    val f = if (t.totalBytes == 0uL) 0f else t.doneBytes.toFloat() / t.totalBytes.toFloat()
                    Box(Modifier.fillMaxWidth(f).fillMaxHeight().background(if (t.outgoing) p.thereWords else p.hereWords))
                }
            }
            Txt(
                when (t.state) {
                    TransferState.WAITING -> say("Starts when {} is back", name)
                    TransferState.PAUSED -> say("Paused, resumes by itself")
                    // No line ends within what is moved in a second.
                    TransferState.ACTIVE -> say("{} of {}, {}/s", size(t.doneBytes), size(t.totalBytes), size(t.bytesPerSecond)).replace("/", "\u2060/\u2060")
                    TransferState.DONE -> if (t.outgoing) say("{} sent to {}", size(t.totalBytes), name) else say("{} from {}", size(t.totalBytes), name)
                    TransferState.FAILED -> t.error ?: say("It did not work")
                    TransferState.CANCELLED -> say("Cancelled")
                },
                style = Type.small,
                color = if (t.state == TransferState.FAILED) p.danger else p.muted,
                lines = 2,
            )
        }
        if (!t.finished) Round(R.drawable.ic_close, say("Cancel"), p.muted) { Wunoo.cancelTransfer(t.id) }
        else if (came != null) Pill(if (came.file == null) say("Show") else say("Open"), fill = p.surface) { came.open(context) }
    }
}
