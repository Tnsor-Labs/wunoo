#!/usr/bin/env python3
"""Tries the part of the browser extension that looks at a page, in a real Chrome without a window.

    python3 scripts/try-extension.py [path of Chrome]

The page stands in for the rest of the extension: something arrives in it from another device, and is
paused, moved and made faster. It tells this script what it saw.
"""

import http.server
import json
import os
import pathlib
import queue
import shutil
import subprocess
import sys
import tempfile
import threading

CONTENT = pathlib.Path(__file__).parent.parent / "apps/browser-extension/content.js"

PAGE = """<!doctype html><title>A film</title><audio id=a controls></audio><script>
const seen = [], listeners = [], all = {};
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
globalThis.browser = { runtime: {
  // It arrives at second 20 and plays at one and a half times the speed.
  sendMessage: async (m) => { seen.push(m); return m.type === "arrived" ? { position: 20, playing: true, speed: 1.5 } : undefined; },
  onMessage: { addListener: (f) => listeners.push(f) },
} };
const tell = (m) => listeners.forEach((f) => f(m));
const last = () => seen.filter((m) => m.type === "player").at(-1)?.player;
// The newest word about the player that fits, or the last one that does not.
async function until(fits) {
  for (let i = 0; i < 100 && !(last() && fits(last())); i++) await wait(50);
  return last();
}
// A minute of silence.
function silence() {
  const n = 60 * 8000, b = new DataView(new ArrayBuffer(44 + n));
  const text = (at, s) => [...s].forEach((c, i) => b.setUint8(at + i, c.charCodeAt(0)));
  text(0, "RIFF"); b.setUint32(4, 36 + n, true); text(8, "WAVEfmt "); b.setUint32(16, 16, true); b.setUint16(20, 1, true);
  b.setUint16(22, 1, true); b.setUint32(24, 8000, true); b.setUint32(28, 8000, true); b.setUint16(32, 1, true); b.setUint16(34, 8, true);
  text(36, "data"); b.setUint32(40, n, true);
  new Uint8Array(b.buffer, 44).fill(128);
  return URL.createObjectURL(new Blob([b], { type: "audio/wav" }));
}
(async () => {
  const a = document.getElementById("a");
  a.src = silence();
  const s = document.createElement("script");
  s.src = "/content.js";
  document.head.append(s);
  all.arrived = await until((p) => p.playing && p.position >= 20 && p.speed === 1.5);
  all.itself = { rate: a.playbackRate, at: a.currentTime, paused: a.paused };
  a.playbackRate = 2;
  all.faster = await until((p) => p.speed === 2);
  tell({ type: "command", action: "pause" });
  all.paused = await until((p) => !p.playing);
  tell({ type: "command", action: "seek", position: 40 });
  all.moved = await until((p) => p.position === 40);
  await fetch("/seen", { method: "POST", body: JSON.stringify(all) });
})().catch((e) => fetch("/seen", { method: "POST", body: JSON.stringify({ error: String(e) }) }));
</script>"""

told = queue.Queue()


class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        what = {"/": ("text/html", PAGE.encode()), "/content.js": ("text/javascript", CONTENT.read_bytes())}.get(self.path)
        self.send_response(200 if what else 404)
        if what:
            self.send_header("Content-Type", what[0] + "; charset=utf-8")
        self.end_headers()
        if what:
            self.wfile.write(what[1])

    def do_POST(self):
        told.put(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
        self.send_response(204)
        self.end_headers()

    def log_message(self, *_):
        pass


def main():
    chrome = sys.argv[1] if len(sys.argv) > 1 else shutil.which("google-chrome") or shutil.which("chromium")
    if not chrome:
        sys.exit("no Chrome here")
    site = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    threading.Thread(target=site.serve_forever, daemon=True).start()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as home:
        # Away from the browser of whoever runs this, and from their session.
        env = {"PATH": os.environ["PATH"], "HOME": home}
        does = subprocess.Popen(
            [chrome, "--headless=new", f"--user-data-dir={home}/profile", "--no-first-run", "--mute-audio", "--disable-gpu",
             "--disable-background-networking", "--autoplay-policy=no-user-gesture-required", f"http://127.0.0.1:{site.server_port}/"],
            env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
        )
        try:
            seen = told.get(timeout=60)
        except queue.Empty:
            does.kill()
            sys.exit("the page said nothing\n" + does.communicate()[1].decode(errors="replace")[-3000:])
        does.terminate()
        does.wait(20)
    print(json.dumps(seen, indent=1))
    now = seen["itself"]
    assert now["rate"] == 1.5 and 20 <= now["at"] < 30 and not now["paused"], "it does not go on where it was"
    assert seen["arrived"]["speed"] == 1.5 and seen["arrived"]["playing"] and seen["arrived"]["duration"] == 60
    assert seen["faster"]["speed"] == 2, "nobody hears that it is faster"
    assert not seen["paused"]["playing"] and seen["moved"]["position"] == 40
    print("it arrives, and says how fast it plays")


main()
