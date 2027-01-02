package app.wunoo

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.ui.Modifier
import app.wunoo.device.Media
import app.wunoo.device.Talks
import app.wunoo.ui.GivePage
import app.wunoo.ui.WunooTheme
import app.wunoo.ui.palette
import kotlinx.coroutines.flow.MutableStateFlow
import uniffi.wunoo.DeviceKind
import uniffi.wunoo.Direction
import uniffi.wunoo.Entry
import uniffi.wunoo.Peer
import uniffi.wunoo.PeerStatus
import uniffi.wunoo.Photo
import uniffi.wunoo.Player
import uniffi.wunoo.Signal
import uniffi.wunoo.Taken
import uniffi.wunoo.TransferState
import uniffi.wunoo.TransferUpdate
import java.io.ByteArrayOutputStream

/**
 * The app with made-up devices, for pictures of its pages: `am start -n app.wunoo/.GalleryActivity
 * --es what several --ei tab 0`. See scripts/android-pictures.sh.
 */
class GalleryActivity : ComponentActivity() {
    override fun onCreate(state: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(state)
        val what = intent.getStringExtra("what").orEmpty()
        if (what.startsWith("call")) {
            call(what)
            return finish()
        }
        val made = day(what)
        // The script that takes the pictures stops it each time.
        if (what != "stopped") app.wunoo.device.Stopped.known = 0
        setContent {
            WunooTheme {
                if (what == "give") GivePage(
                    listOf("http://192.168.1.20:47474/7tvasha7", "http://10.0.0.7:47474/7tvasha7"), Taken(1u, 0u, 9_800_000u, 24_000_000u),
                    Modifier.background(palette.ground).systemBarsPadding(),
                ) {}
                else App(made, intent.getIntExtra("tab", 0), intent.getStringExtra("wish"))
            }
        }
    }

    /** The page of a call of another phone: `call` is on it, `call-rings` there, and `call-here` has come over. */
    private fun call(what: String) {
        fun set(name: String, value: Any) {
            val f = Talks::class.java.getDeclaredField(name).apply { isAccessible = true }
            @Suppress("UNCHECKED_CAST") (f.get(Talks) as MutableStateFlow<Any>).value = value
        }
        val rings = what == "call-rings"
        set("_calls", mapOf("p" to Talks.Call("p", "Marta Sousa", "WhatsApp", rings, null, if (rings) null else Media.clock() - 83_000)))
        // Aloud, or it would be dark near anything.
        Talks.loud.value = true
        if (what == "call-here") set("_now", Talks.Talk("x", "p", "d", ready = true, on = true))
        startActivity(CallActivity.intent(this, "p"))
    }

    private fun day(what: String): WunooState {
        val desk = peer("d", "Desk", DeviceKind.LAPTOP, 64)
        val tablet = peer("t", "Living room tablet", DeviceKind.TABLET, 35)
        val phone = peer("p", "Ana's phone", DeviceKind.PHONE, 82).copy(signal = Signal(3u, "5G"))
        val away = peer("w", "Work laptop", DeviceKind.LAPTOP, null).copy(status = PeerStatus.OFFLINE)
        val song = player("s", "Spotify", "Slow tide", "Marta and the Harbour", cover(300, 300, 0xFF601846.toInt(), 0xFFDC783C.toInt()))
        val shots = (0..8).map { Photo("$it", "$it.jpg", 0uL, cover(240, 240, 0xFF0A5AA0.toInt() + it * 0x180000, 0xFFF0C850.toInt() - it * 0x0F00)) }
        val film = player("v", "YouTube", "How a lighthouse lens is made", "Workshop films", cover(480, 270, 0xFF185A6E.toInt(), 0xFFE6BE78.toInt()))
        val at = Media.clock()
        // As if it had just been read.
        Media::class.java.getDeclaredField("readAt").apply { isAccessible = true }.setLong(Media, at)
        val s = WunooState(name = "This phone", known = true, coverColors = what != "plain", peers = listOf(desk))
        return when (what) {
            "first" -> s.copy(peers = listOf(tablet.copy(status = PeerStatus.NEARBY)))
            "quiet", "plain" -> s
            "away" -> s.copy(peers = listOf(desk.copy(outside = true), phone), fromAnywhere = true, photos = mapOf("p" to shots))
            "one" -> s.copy(there = mapOf("d" to WunooState.Remote(listOf(film), at)))
            "send" -> s.copy(peers = listOf(desk, tablet, phone, away), sending = Parcel.Screen)
            "find" -> {
                fun has(on: String, vararg all: Pair<String, Int>) = on to WunooState.Folder(on, "", "lisbon", entries = all.map { (name, size) ->
                    Entry(name, size == 0, size.toULong() * 1000u, size.toULong())
                })
                val found = mapOf(
                    has("d", "Documents/Lisbon tickets.pdf" to 212, "Films/A week in Lisbon.mp4" to 1_100_000),
                    has("p", "DCIM/Lisbon 2026" to 0, "Download/lisbon map.png" to 3400), "t" to WunooState.Folder("t", "", "lisbon"),
                    has(HERE, "Documents/Notes from Lisbon.pdf" to 38),
                )
                s.copy(peers = listOf(desk, tablet, phone), lends = mapOf("d" to true, "p" to true), search = WunooState.Search("lisbon", found))
            }
            else -> s.copy(
                peers = listOf(desk, tablet, phone, away), here = listOf(song), volumes = mapOf("d" to 60),
                there = mapOf("d" to WunooState.Remote(listOf(film), at)), photos = mapOf("p" to shots),
                transfers = listOf(
                    transfer("a", "holiday.mp4", Direction.OUTGOING, TransferState.ACTIVE),
                    transfer("b", "Report.pdf", Direction.INCOMING, TransferState.DONE),
                ),
            )
        }
    }

    private fun peer(id: String, name: String, kind: DeviceKind, battery: Int?) = Peer(
        id = id, name = name, kind = kind, os = "", status = PeerStatus.CONNECTED, battery = battery?.toUByte(),
        charging = false, signal = null, camera = true, microphone = true, along = true, bluetooth = false, outside = false,
    )

    private fun player(id: String, app: String, title: String, artist: String, art: ByteArray) = Player(
        id = id, app = app, title = title, artist = artist, album = "", playing = true, positionMs = 83_000u, durationMs = 254_000u,
        canSeek = true, canNext = true, canPrevious = true, url = null, art = art, speed = null,
    )

    private fun transfer(id: String, title: String, way: Direction, state: TransferState) = TransferUpdate(
        id = id, peer = "d", direction = way, state = state, title = title, fileCount = 1u, totalBytes = 90_000_000u,
        doneBytes = 38_000_000u, bytesPerSecond = 18_000_000u, saved = emptyList(), error = null, photos = false,
    )

    private fun cover(w: Int, h: Int, from: Int, to: Int): ByteArray {
        val b = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        val c = Canvas(b)
        c.drawPaint(Paint().apply { shader = LinearGradient(0f, 0f, w.toFloat(), h.toFloat(), from, to, Shader.TileMode.CLAMP) })
        val ring = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeWidth = 14f; color = 0x18FFFFFF }
        for (r in 1..12) c.drawCircle(w * .7f, h * .4f, r * 28f, ring)
        return ByteArrayOutputStream().also { b.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }
}
