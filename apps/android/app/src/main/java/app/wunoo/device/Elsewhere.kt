package app.wunoo.device

import app.wunoo.say
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadata
import android.media.VolumeProvider
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import app.wunoo.LinkService
import app.wunoo.R
import app.wunoo.Wunoo
import app.wunoo.WunooState
import uniffi.wunoo.MediaAction
import uniffi.wunoo.Msg
import uniffi.wunoo.Player

/**
 * What plays on other devices, offered to Android as if it played here. That puts it in
 * the control centre, on the lock screen, and under the volume and headset buttons.
 */
object Elsewhere {
    private const val HERE = "here"
    /** Something paused may be picked up again; something forgotten should not linger. */
    private const val LINGER = 10 * 60_000L
    private val main = Handler(Looper.getMainLooper())

    class Shown(val device: String, val session: MediaSession) {
        lateinit var player: Player
        var name = ""
        var art: Bitmap? = null
        var artBytes: ByteArray? = null
        var volume: VolumeProvider? = null
        var lastPlayed = 0L
        /** The control centre has one line for this, and where it plays matters most. */
        val line get() = say("{}, on {}", player.artist.ifEmpty { player.app }, name)
        /** All that a notification shows; seeking and time passing are the session's. */
        val look get() = listOf(player.title, player.artist, player.app, player.playing, name, art)
    }

    private val shown = LinkedHashMap<String, Shown>()

    /** Playing first, then what played last. Main thread only. */
    fun list() = shown.values.sortedWith(compareBy({ !it.player.playing }, { -it.lastPlayed }))

    private val again = Runnable { update(Wunoo.context, Wunoo.state.value) }

    fun update(c: Context, s: WunooState) {
        val now = Media.clock()
        val on = s.online.associateBy { it.id }
        for (id in shown.keys.toList()) {
            val best = on[id]?.let { s.best(id) }
            val old = shown.getValue(id)
            val over = best == null || (!best.playing && !old.player.playing && now - old.lastPlayed > LINGER)
            if (over) shown.remove(id)?.session?.release()
        }
        for ((id, peer) in on) {
            val best = s.best(id) ?: continue
            if (id !in shown && !best.playing) continue
            val x = shown.getOrPut(id) { Shown(id, session(c, id)) }
            if (best.playing) x.lastPlayed = now
            val renamed = x.name != peer.name
            x.name = peer.name
            show(x, renamed, best, s.there.getValue(id).at, s.volumes[id])
        }
        main.removeCallbacks(again)
        shown.values.filter { !it.player.playing }.minOfOrNull { it.lastPlayed }?.let {
            main.postDelayed(again, (it + LINGER - now + 1000).coerceAtLeast(1000))
        }
        LinkService.update(c)
    }

    private fun session(c: Context, id: String) = MediaSession(c, "wunoo").apply {
        fun act(a: MediaAction) {
            shown[id]?.let { Wunoo.control(id, it.player.id, a) }
        }
        setCallback(object : MediaSession.Callback() {
            override fun onPlay() = act(MediaAction.Play)
            override fun onPause() = act(MediaAction.Pause)
            override fun onStop() = act(MediaAction.Pause)
            override fun onSkipToNext() = act(MediaAction.Next)
            override fun onSkipToPrevious() = act(MediaAction.Previous)
            override fun onSeekTo(pos: Long) = act(MediaAction.Seek(pos.coerceAtLeast(0).toULong()))
            override fun onCustomAction(action: String, extras: Bundle?) {
                if (action == HERE) shown[id]?.let { Wunoo.continueHere(id, it.player.id) }
            }
        }, main)
        setSessionActivity(Notices.app(c))
        isActive = true
    }

    private fun show(x: Shown, renamed: Boolean, p: Player, at: Long, volume: Int?) {
        val fresh = runCatching { x.player }.getOrNull()
        x.player = p
        if (!p.art.contentEquals(x.artBytes)) {
            x.artBytes = p.art
            x.art = p.art?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }
        }
        if (fresh == null || renamed || fresh.copy(playing = p.playing, positionMs = p.positionMs, speed = p.speed) != p) {
            x.session.setMetadata(
                MediaMetadata.Builder()
                    .putString(MediaMetadata.METADATA_KEY_TITLE, p.title)
                    .putString(MediaMetadata.METADATA_KEY_ARTIST, x.line)
                    .putString(MediaMetadata.METADATA_KEY_ALBUM, say("{} on {}", p.app, x.name))
                    .putLong(MediaMetadata.METADATA_KEY_DURATION, p.durationMs?.toLong() ?: -1)
                    .apply { x.art?.let { putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it) } }
                    .build(),
            )
        }
        var can = PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE
        if (p.canNext) can = can or PlaybackState.ACTION_SKIP_TO_NEXT
        if (p.canPrevious) can = can or PlaybackState.ACTION_SKIP_TO_PREVIOUS
        if (p.canSeek) can = can or PlaybackState.ACTION_SEEK_TO
        x.session.setPlaybackState(
            PlaybackState.Builder()
                .setActions(can)
                .setState(
                    if (p.playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED,
                    p.positionMs?.toLong() ?: PlaybackState.PLAYBACK_POSITION_UNKNOWN, if (p.playing) p.speed ?: 1f else 0f, at,
                )
                .addCustomAction(HERE, say("Continue here"), R.drawable.ic_here)
                .build(),
        )
        if (volume == null) return
        val v = x.volume
        if (v != null) {
            if (v.currentVolume != volume) v.currentVolume = volume
            return
        }
        x.volume = object : VolumeProvider(VOLUME_CONTROL_ABSOLUTE, 100, volume) {
            override fun onSetVolumeTo(to: Int) = set(to)
            override fun onAdjustVolume(direction: Int) {
                if (direction != 0) set(currentVolume + direction * 5)
            }

            private fun set(to: Int) {
                currentVolume = to.coerceIn(0, 100)
                Wunoo.send(Msg.SetVolume(currentVolume.toUByte()), x.device)
            }
        }.also(x.session::setPlaybackToRemote)
    }
}
