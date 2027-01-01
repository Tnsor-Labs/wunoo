package app.wunoo.device

import android.content.ComponentName
import android.content.Context
import android.graphics.Bitmap
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import app.wunoo.PhoneListener
import app.wunoo.Wunoo
import java.io.ByteArrayOutputStream
import kotlin.math.abs
import uniffi.wunoo.Handoff
import uniffi.wunoo.MediaAction
import uniffi.wunoo.Player

/** Everything that plays on this phone, through the sessions apps publish. */
object Media {
    private val main = Handler(Looper.getMainLooper())
    private val controllers = LinkedHashMap<String, Pair<MediaController, MediaController.Callback>>()
    /** When each player's position was read. */
    private var readAt = 0L
    private var arriving: Arrival? = null

    private class Seen(val playing: Boolean, val began: Long, val heard: Long)
    private var seen = emptyMap<String, Seen>()

    /** Some players pause for a moment between two songs. That is not a new beginning. */
    private const val GAP = 3000

    private data class Arrival(val item: Handoff, val pkg: String?, val until: Long, val placed: Long? = null)

    fun clock() = SystemClock.elapsedRealtime()

    private val sessions = MediaSessionManager.OnActiveSessionsChangedListener { update(it.orEmpty()) }

    /** Needs notification access, which is what Android ties this to. */
    fun start(context: Context) {
        val m = context.getSystemService(MediaSessionManager::class.java)
        val me = ComponentName(context, PhoneListener::class.java)
        try {
            m.addOnActiveSessionsChangedListener(sessions, me, main)
            main.post { update(m.getActiveSessions(me)) }
        } catch (e: SecurityException) {
            android.util.Log.w("wunoo", "no access to media sessions", e)
        }
    }

    fun stop(context: Context) {
        context.getSystemService(MediaSessionManager::class.java).removeOnActiveSessionsChangedListener(sessions)
        main.post { update(emptyList()) }
    }

    private fun key(c: MediaController) = "${c.packageName}#${c.sessionToken.hashCode()}"

    private fun update(active: List<MediaController>) {
        val now = active.filter { it.packageName !in MIRRORS }.associateBy(::key)
        controllers.keys.minus(now.keys).forEach { k ->
            controllers.remove(k)?.let { (c, cb) -> c.unregisterCallback(cb) }
        }
        for ((k, c) in now) {
            if (k in controllers) continue
            val cb = object : MediaController.Callback() {
                override fun onPlaybackStateChanged(s: PlaybackState?) = publishSoon()
                override fun onMetadataChanged(m: MediaMetadata?) = publishSoon()
                override fun onSessionDestroyed() = publishSoon()
            }
            c.registerCallback(cb, main)
            controllers[k] = c to cb
        }
        publishSoon()
    }

    private val publish = Runnable {
        readAt = clock()
        val found = controllers.values.mapNotNull { (c, _) -> read(c)?.let { it to c } }
        seen = found.associate { (player, c) ->
            val s = seen[player.id]
            // One that has just paused was heard until now. Of those paused before we looked,
            // the app knows when that was.
            val heard = if (player.playing || s?.playing == true) readAt else s?.heard ?: c.playbackState?.lastPositionUpdateTime ?: 0
            val goesOn = s != null && (s.playing || !player.playing || readAt - s.heard < GAP)
            player.id to Seen(player.playing, if (goesOn) s.began else readAt, heard)
        }
        // The one people mean comes first: of those that play the one that began last, of the
        // others the one heard last.
        val players = found.map { it.first }.sortedWith(
            compareByDescending<Player> { it.playing }.thenByDescending { p -> seen.getValue(p.id).let { if (p.playing) it.began else it.heard } },
        )
        Wunoo.setHere(players)
        finishArrival()
    }

    /** Apps report in bursts, some without a pause: the first of them sets the time. */
    private fun publishSoon() {
        if (!main.hasCallbacks(publish)) main.postDelayed(publish, 150)
    }

    private fun read(c: MediaController): Player? {
        val s = c.playbackState ?: return null
        val m = c.metadata ?: return null
        val title = m.getString(MediaMetadata.METADATA_KEY_DISPLAY_TITLE)
            ?: m.getString(MediaMetadata.METADATA_KEY_TITLE)
        if (title.isNullOrBlank() || s.state in INACTIVE) return null
        val playing = s.state == PlaybackState.STATE_PLAYING || s.state == PlaybackState.STATE_BUFFERING
        val position = if (s.position < 0) null else {
            val since = if (playing) clock() - s.lastPositionUpdateTime else 0
            (s.position + since * s.playbackSpeed).toLong().coerceAtLeast(0)
        }
        fun can(a: Long) = s.actions and a != 0L
        return Player(
            id = key(c),
            app = appName(c.packageName),
            title = title,
            artist = (m.getString(MediaMetadata.METADATA_KEY_ARTIST)
                ?: m.getString(MediaMetadata.METADATA_KEY_DISPLAY_SUBTITLE)
                ?: m.getString(MediaMetadata.METADATA_KEY_ALBUM_ARTIST)).orEmpty(),
            album = m.getString(MediaMetadata.METADATA_KEY_ALBUM).orEmpty(),
            playing = playing,
            positionMs = position?.toULong(),
            durationMs = m.getLong(MediaMetadata.METADATA_KEY_DURATION).takeIf { it > 0 }?.toULong(),
            canSeek = can(PlaybackState.ACTION_SEEK_TO),
            canNext = can(PlaybackState.ACTION_SKIP_TO_NEXT),
            canPrevious = can(PlaybackState.ACTION_SKIP_TO_PREVIOUS),
            url = link(m),
            art = art(m),
            speed = s.playbackSpeed.takeIf { it in .05f..16f && abs(it - 1) > .005f },
        )
    }

    /** The address of what is playing, for the apps that publish it. */
    private fun link(m: MediaMetadata): String? {
        val ids = listOf(
            m.getString(MediaMetadata.METADATA_KEY_MEDIA_URI),
            m.getString(MediaMetadata.METADATA_KEY_MEDIA_ID),
        )
        for (id in ids.filterNotNull()) {
            if (id.startsWith("https://")) return id
            val parts = id.split(":")
            if (parts.size == 3 && parts[0] == "spotify") return "https://open.spotify.com/${parts[1]}/${parts[2]}"
        }
        return null
    }

    private var lastArt: Pair<Int, ByteArray>? = null

    private fun art(m: MediaMetadata): ByteArray? {
        val b = m.getBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART)
            ?: m.getBitmap(MediaMetadata.METADATA_KEY_ART)
            ?: m.getBitmap(MediaMetadata.METADATA_KEY_DISPLAY_ICON)
            ?: return null
        lastArt?.let { (id, bytes) -> if (id == b.generationId) return bytes }
        return jpeg(b, 400).also { lastArt = b.generationId to it }
    }

    fun jpeg(b: Bitmap, max: Int): ByteArray {
        val soft = if (b.config == Bitmap.Config.HARDWARE) b.copy(Bitmap.Config.ARGB_8888, false) else b
        val k = minOf(1f, max.toFloat() / maxOf(b.width, b.height))
        val small = Bitmap.createScaledBitmap(
            soft, (b.width * k).toInt().coerceAtLeast(1), (b.height * k).toInt().coerceAtLeast(1), true,
        )
        return ByteArrayOutputStream().also { small.compress(Bitmap.CompressFormat.JPEG, 82, it) }.toByteArray()
    }

    fun appName(pkg: String): String = try {
        val pm = Wunoo.context.packageManager
        pm.getApplicationLabel(pm.getApplicationInfo(pkg, 0)).toString()
    } catch (_: Exception) {
        pkg.substringAfterLast('.')
    }

    /** The player with its position brought up to date. */
    fun now(p: Player): Player {
        val pos = p.positionMs ?: return p
        if (!p.playing) return p
        val t = pos + ran(p, readAt).toULong()
        return p.copy(positionMs = p.durationMs?.let { minOf(t, it) } ?: t)
    }

    /** How far it has played since then. */
    fun ran(p: Player, since: Long): Long = ((clock() - since).coerceAtLeast(0) * (p.speed ?: 1f).toDouble()).toLong()

    fun control(id: String, action: MediaAction) {
        main.post {
            val t = controllers[id]?.first?.transportControls ?: return@post
            when (action) {
                MediaAction.PlayPause ->
                    if (controllers[id]?.first?.playbackState?.state == PlaybackState.STATE_PLAYING) t.pause() else t.play()
                MediaAction.Play -> t.play()
                MediaAction.Pause -> t.pause()
                MediaAction.Next -> t.skipToNext()
                MediaAction.Previous -> t.skipToPrevious()
                is MediaAction.Seek -> t.seekTo(action.positionMs.toLong())
            }
        }
    }

    /** The session behind a link that was just shared, if it is the thing being shared. */
    fun playerForLink(url: String, fromPackage: String?): Player? {
        val host = Uri.parse(url).host.orEmpty()
        val pkg = fromPackage ?: when {
            host.endsWith("music.youtube.com") -> "com.google.android.apps.youtube.music"
            host.endsWith("youtube.com") || host == "youtu.be" -> "com.google.android.youtube"
            host.endsWith("spotify.com") -> "com.spotify.music"
            else -> return null
        }
        return Wunoo.state.value.here.find { it.id.startsWith("$pkg#") }
    }

    /** Something was opened here; put it at the right position once it shows up. */
    fun expect(item: Handoff, pkg: String?) {
        main.post {
            arriving = Arrival(item, pkg, clock() + 30_000)
            finishArrival()
        }
    }

    private fun finishArrival() {
        val a = arriving ?: return
        if (clock() > a.until) {
            arriving = null
            return
        }
        val (c, _) = controllers.values.find { (c, _) -> matches(c, a) } ?: return
        val position = a.item.positionMs?.toLong()
        val state = c.playbackState ?: return
        // The right thing is loaded. Seeking before it plays is ignored by many apps.
        if (state.state != PlaybackState.STATE_PLAYING) {
            // Once it has played, a pause is the user's.
            if (a.item.playing && a.placed == null) c.transportControls.play()
            return
        }
        if (position == null) {
            arriving = null
            return
        }
        val now = clock()
        val at = state.position + ((now - state.lastPositionUpdateTime) * state.playbackSpeed).toLong()
        val since = a.placed
        if (since == null) {
            val speed = a.item.speed
            if (speed != null && state.actions and SPEED != 0L) c.transportControls.setPlaybackSpeed(speed)
            if (abs(at - position) > 4_000) c.transportControls.seekTo(position)
            // If the app had this loaded already, it plays before it has dealt with the link,
            // and then starts over. Watch it for a moment.
            arriving = a.copy(placed = now, until = now + SETTLES)
        } else if (at < 4_000 && position + (now - since) > at + 4_000) {
            c.transportControls.seekTo(position + (now - since))
        }
    }

    private const val SETTLES = 8_000L

    /** The name that it has for this is newer than the oldest Android that Wunoo is for. */
    private const val SPEED = 1L shl 22

    private fun matches(c: MediaController, a: Arrival): Boolean {
        if (a.pkg != null && c.packageName != a.pkg) return false
        val t = c.metadata?.getString(MediaMetadata.METADATA_KEY_TITLE)?.lowercase() ?: return false
        val want = a.item.title.lowercase()
        return want.isEmpty() || t.contains(want) || want.contains(t)
    }

    /** These show what plays on other devices, ours included. */
    private val MIRRORS = setOf(Wunoo.context.packageName, "org.kde.kdeconnect_tp")

    private val INACTIVE = setOf(PlaybackState.STATE_NONE, PlaybackState.STATE_STOPPED, PlaybackState.STATE_ERROR)
}
