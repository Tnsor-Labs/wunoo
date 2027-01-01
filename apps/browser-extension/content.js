// Watches the media elements of one frame and reports the one that matters.
// Everything is driven by media events; an idle page costs nothing.
(() => {
  if (globalThis.wunooWatching) return;
  globalThis.wunooWatching = true;
  const api = globalThis.browser ?? globalThis.chrome;
  let current = null;
  let reported = false;
  let arrival = null;

  // Hover previews, background loops and interface sounds are not "watching".
  const counts = (el) => {
    const d = el.duration;
    if (Number.isFinite(d) && d < 8) return false;
    return !(el.muted && (el.loop || !el.controls) && !location.hostname.endsWith("youtube.com"));
  };

  const send = (msg) => {
    try {
      return api.runtime.sendMessage(msg).catch(() => {});
    } catch {
      // The extension was updated or removed; this script is an orphan.
    }
  };

  const meta = () => {
    const m = navigator.mediaSession?.metadata;
    const art = m?.artwork?.length ? m.artwork[m.artwork.length - 1].src : null;
    return {
      title: m?.title || document.title.replace(/ - YouTube$/, "").replace(/^\(\d+\) /, ""),
      artist: m?.artist || "",
      album: m?.album || "",
      art: art || document.querySelector('meta[property="og:image"]')?.content || null,
    };
  };

  const youtubeButton = (cls) => {
    const b = document.querySelector(cls);
    return b && b.getAttribute("aria-disabled") !== "true" && b.offsetParent !== null ? b : null;
  };

  function report() {
    if (!current || !current.isConnected && current.paused) {
      if (reported) send({ type: "gone" });
      reported = false;
      return;
    }
    if (!counts(current)) return;
    reported = true;
    send({
      type: "player",
      player: {
        url: location.href,
        ...meta(),
        playing: !current.paused && !current.ended,
        position: current.currentTime,
        duration: Number.isFinite(current.duration) ? current.duration : null,
        speed: current.playbackRate,
        canNext: !!youtubeButton(".ytp-next-button"),
        canPrevious: !!youtubeButton(".ytp-prev-button"),
      },
    });
  }

  let pending = 0;
  const reportSoon = () => {
    clearTimeout(pending);
    // Titles are often set just after playback starts.
    pending = setTimeout(report, 250);
  };

  function onMedia(e) {
    const el = e.target;
    if (!(el instanceof HTMLMediaElement)) return;
    if (e.type === "play" || e.type === "playing" || !current?.isConnected) current = el;
    if (el !== current) return;
    if (arrival && e.type !== "pause" && el.readyState >= 1 && counts(el)) land(el);
    if (e.type === "emptied" && !el.src && !el.currentSrc) current = null;
    reportSoon();
  }
  for (const t of ["play", "playing", "pause", "seeked", "ratechange", "loadedmetadata", "durationchange", "ended", "emptied"]) {
    // Media events do not bubble, but they can be captured.
    document.addEventListener(t, onMedia, true);
  }

  // This page was opened to continue something: go to the right second.
  function land(el) {
    const { position, playing, speed } = arrival;
    arrival = null;
    if (position && Math.abs(el.currentTime - position) > 3) el.currentTime = position;
    if (speed) el.playbackRate = speed;
    // May be refused without a click on the page; it then waits at the right spot.
    if (playing) el.play().catch(() => {});
  }

  api.runtime.onMessage.addListener((m) => {
    if (m.type === "report") {
      report();
    } else if (m.type === "command" && current) {
      const el = current;
      switch (m.action) {
        case "play": el.play().catch(() => {}); break;
        case "pause": el.pause(); break;
        case "play_pause": el.paused ? el.play().catch(() => {}) : el.pause(); break;
        case "seek": el.currentTime = m.position; break;
        case "next": youtubeButton(".ytp-next-button")?.click(); break;
        case "previous": youtubeButton(".ytp-prev-button")?.click(); break;
      }
    }
  });

  // Injected late, into a page where something may already be playing.
  current = [...document.querySelectorAll("video, audio")].find((el) => !el.paused) ?? null;
  if (current) reportSoon();

  addEventListener("pagehide", () => {
    if (reported) send({ type: "gone" });
    reported = false;
  });

  send({ type: "arrived" })?.then((a) => {
    if (!a) return;
    arrival = a;
    const el = current ?? document.querySelector("video, audio");
    if (el && el.readyState >= 1) {
      current = el;
      land(el);
    }
  });
})();
