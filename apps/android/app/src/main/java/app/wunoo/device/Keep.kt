package app.wunoo.device

import app.wunoo.say
import android.Manifest.permission
import android.content.ContentUris
import android.content.Context
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.net.ConnectivityManager
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.provider.MediaStore.Files.FileColumns
import android.util.Log
import androidx.core.content.ContextCompat
import app.wunoo.Files
import app.wunoo.Wunoo
import app.wunoo.finished
import app.wunoo.isOnline
import app.wunoo.outgoing
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import uniffi.wunoo.FileSource
import uniffi.wunoo.Msg
import uniffi.wunoo.TransferState
import uniffi.wunoo.TransferUpdate
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** What is taken here goes to the devices that keep it, by itself. */
object Keep {
    /**
     * What one device has: whatever Android has counted up to [seen] in that [version] of its list
     * of pictures. Nothing that was there before [from], in seconds, is meant.
     */
    private class Mark(val seen: Long, val from: Long, val version: String) {
        override fun toString() = "$seen $from $version"

        companion object {
            fun of(s: String?): Mark? {
                val (seen, from, version) = s?.split(" ", limit = 3)?.takeIf { it.size == 3 } ?: return null
                return Mark(seen.toLongOrNull() ?: return null, from.toLongOrNull() ?: return null, version)
            }
        }
    }

    private fun prefs(c: Context) = c.getSharedPreferences("keep", Context.MODE_PRIVATE)
    private val _by by lazy { MutableStateFlow(prefs(Wunoo.context).all.keys.toSet()) }

    /** The devices that keep it. */
    val by by lazy { _by.asStateFlow() }

    private val _could = MutableStateFlow(emptySet<String>())

    /** Those that would, if they were asked. */
    val could = _could.asStateFlow()

    /** What is on its way to a device, and what it has seen once it is there. */
    private class Batch(val id: String, val then: Mark)

    private val batches = mutableMapOf<String, Batch>()

    /** Held while [batches] is looked at or changed. */
    private val one = Mutex()
    private val main = Handler(Looper.getMainLooper())
    private var observer: ContentObserver? = null

    private fun note(c: Context, peer: String, m: Mark?) {
        prefs(c).edit().run { if (m == null) remove(peer) else putString(peer, m.toString()) }.apply()
        _by.value = prefs(c).all.keys.toSet()
        main.post { watch(c) }
    }

    /** [peer] says whether it keeps what is taken here from now on. It does so each time it is there. */
    fun asked(c: Context, peer: String, on: Boolean) {
        _could.update { it + peer }
        val new = on != (peer in by.value)
        if (new) Wunoo.scope.launch(Dispatchers.IO) {
            one.withLock {
                val now = Mark(MediaStore.getGeneration(c, MediaStore.VOLUME_EXTERNAL_PRIMARY), System.currentTimeMillis() / 1000, MediaStore.getVersion(c))
                note(c, peer, now.takeIf { on })
                if (!on) batches.remove(peer)?.let { Wunoo.cancelTransfer(it.id) }
            }
            if (on) Notices.keeps(c, peer, Wunoo.nameOf(peer)) else Notices.cancelKeeps(c, peer)
        } else if (on) {
            look(c, peer)
        }
        main.post { watch(c) }
    }

    /** Whoever holds this phone wants that device to keep it, or no longer. */
    fun wish(c: Context, peer: String, on: Boolean) {
        val told = Wunoo.send(Msg.PhotosKept(on), peer)
        // It says so itself once it does.
        if (!on) asked(c, peer, false) else if (!told) Wunoo.toast(say("{} is not reachable right now", Wunoo.nameOf(peer)))
    }

    fun permissionChanged(c: Context) {
        main.post { watch(c) }
        by.value.forEach { look(c, it) }
    }

    fun unpaired(c: Context, peer: String) {
        if (peer in by.value) asked(c, peer, false)
        _could.update { it - peer }
    }

    /** One that is on its way got further. */
    fun moved(c: Context, u: TransferUpdate) {
        if (u.finished && u.outgoing) Wunoo.scope.launch(Dispatchers.IO) {
            val done = one.withLock {
                val b = batches[u.peer]?.takeIf { it.id == u.id } ?: return@launch
                batches.remove(u.peer)
                // If it failed, it is tried again with the next one, or when that device is back.
                (u.state == TransferState.DONE && u.peer in by.value).also { if (it) note(c, u.peer, b.then) }
            }
            if (done) look(c, u.peer)
        }
    }

    private fun look(c: Context, peer: String) {
        Wunoo.scope.launch(Dispatchers.IO) {
            one.withLock {
                val d = Wunoo.state.value.peers.find { it.id == peer }
                // They are too large for Bluetooth, and for what a mobile network costs.
                val there = d != null && d.isOnline && !d.bluetooth && !(d.outside && c.getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered)
                if (!there || peer in batches || !Photos.allowed(c)) return@launch
                val mark = Mark.of(prefs(c).getString(peer, null)) ?: return@launch
                val (files, then) = since(c, mark)
                if (files.isEmpty()) return@launch
                Log.d("wunoo", "${files.size} new photos for ${d.name}")
                Wunoo.sendPhotos(files, peer)?.let { batches[peer] = Batch(it, then) }
            }
        }
    }

    private fun watch(c: Context) {
        val wanted = by.value.isNotEmpty() && Photos.allowed(c)
        if (wanted == (observer != null)) return
        if (!wanted) {
            observer?.let(c.contentResolver::unregisterContentObserver)
            observer = null
            return
        }
        // Each is announced several times while it is being written.
        val news = Runnable { by.value.forEach { look(c, it) } }
        observer = object : ContentObserver(main) {
            override fun onChange(self: Boolean) {
                main.removeCallbacks(news)
                main.postDelayed(news, 1500)
            }
        }.also { c.contentResolver.registerContentObserver(ALL, true, it) }
    }

    /** The next ones that [m] has not seen, and what it has seen once it has them. */
    private fun since(c: Context, m: Mark): Pair<List<FileSource>, Mark> {
        val version = MediaStore.getVersion(c)
        // Android counts anew. Whoever has them already says so.
        var seen = if (version == m.version) m.seen else 0
        val files = mutableListOf<FileSource>()
        var size = 0L
        val columns = arrayOf(FileColumns._ID, FileColumns.MEDIA_TYPE, FileColumns.DATE_ADDED, FileColumns.DATE_TAKEN, FileColumns.GENERATION_MODIFIED)
        // Taken with a camera, and written to the end.
        val where = "${FileColumns.GENERATION_MODIFIED} > ? AND ${FileColumns.DATE_ADDED} >= ? AND ${FileColumns.IS_PENDING} = 0" +
            " AND ${FileColumns.MEDIA_TYPE} IN (${FileColumns.MEDIA_TYPE_IMAGE}, ${FileColumns.MEDIA_TYPE_VIDEO})" +
            " AND ${FileColumns.RELATIVE_PATH} LIKE 'DCIM/%' AND ${FileColumns.RELATIVE_PATH} NOT LIKE '%screen%'"
        val month = SimpleDateFormat("yyyy-MM", Locale.ROOT)
        runCatching {
            c.contentResolver.query(ALL, columns, where, arrayOf("$seen", "${m.from}"), "${FileColumns.GENERATION_MODIFIED} ASC")?.use {
                while (files.size < MOST && size < ROOM && it.moveToNext()) {
                    val taken = it.getLong(3).takeIf { t -> t > 0 } ?: (it.getLong(2) * 1000)
                    open(c, it.getLong(0), it.getInt(1) == FileColumns.MEDIA_TYPE_VIDEO)?.let { f ->
                        files += f.copy(name = "${month.format(Date(taken))}/${f.name}")
                        size += f.size.toLong()
                    }
                    seen = it.getLong(4)
                }
            }
        }.onFailure { Log.w("wunoo", "cannot look for new photos", it) }
        return files to Mark(seen, m.from, version)
    }

    private fun open(c: Context, id: Long, video: Boolean): FileSource? {
        val all = if (video) MediaStore.Video.Media.EXTERNAL_CONTENT_URI else MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        val uri = ContentUris.withAppendedId(all, id)
        // Otherwise Android takes out where it was taken.
        val may = ContextCompat.checkSelfPermission(c, permission.ACCESS_MEDIA_LOCATION) == PackageManager.PERMISSION_GRANTED
        return Files.open(c, if (may) MediaStore.setRequireOriginal(uri) else uri)
    }

    private val ALL: Uri = MediaStore.Files.getContentUri(MediaStore.VOLUME_EXTERNAL)

    /** So many go at once, as each of them stays open until it is there. */
    private const val MOST = 30
    private const val ROOM = 200L shl 20
}
