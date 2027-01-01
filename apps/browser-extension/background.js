// Connects tabs to the Wunoo app through native messaging.
const api = globalThis.browser ?? globalThis.chrome;
const HOST = "app.wunoo.host";

let port = null;
let devices = [];
/** "tab:frame" -> player */
const players = new Map();
/** tab id -> where to resume */
const arrivals = new Map();

/** Tabs opened before the extension was ready have no script yet, so they get one. */
function ensure(tab) {
  if (!/^https?:/.test(tab.url ?? "")) return;
  api.tabs.sendMessage(tab.id, { type: "report" }).catch(() =>
    api.scripting.executeScript({ target: { tabId: tab.id, allFrames: true }, files: ["content.js"] }).catch(() => {}));
}

function connect() {
  if (port) return;
  try {
    port = api.runtime.connectNative(HOST);
  } catch {
    return;
  }
  port.onMessage.addListener(onApp);
  port.onDisconnect.addListener(() => {
    void api.runtime.lastError;
    port = null;
    devices = [];
    paint();
  });
  // This worker may have been restarted: ask the tabs what they are doing.
  api.tabs.query({}).then((tabs) => tabs.forEach(ensure));
  publish();
}

const toApp = (m) => {
  connect();
  try {
    port?.postMessage(m);
  } catch {
    port = null;
  }
};

let queued = 0;
function publish() {
  clearTimeout(queued);
  queued = setTimeout(() => {
    const list = [...players].map(([id, p]) => ({ id, ...p }));
    // Playing first, then most recent.
    list.sort((a, b) => b.playing - a.playing || b.at - a.at);
    toApp({ type: "players", players: list });
  }, 60);
}

// The same as in popup.js, but this starts before the words are there.
let words = {};
const say = (text, ...rest) => (words[text] ?? text).replaceAll(/\{(\d*)\}/g, (_, n) => (n ? rest[n] : rest.shift()) ?? "");
fetch(api.runtime.getURL("words.json")).then((r) => r.json()).then((all) => {
  words = all[api.i18n.getUILanguage().split("-")[0]] ?? {};
  paint();
}, () => {});

function paint() {
  api.action.setBadgeText({ text: port ? "" : "!" });
  api.action.setBadgeBackgroundColor({ color: "#B8243F" });
  // A page is about now, so only what can open it now is offered.
  const online = devices.filter((d) => d.online);
  const list = online.length ? online : devices.slice(0, 1);
  api.contextMenus.removeAll(() => {
    for (const what of list.length ? ["page", "link"] : []) {
      const add = (id, title, parentId) => api.contextMenus.create({ id, title, parentId, contexts: [what] });
      if (list.length === 1) {
        const name = list[0].name;
        add(`${what}:${list[0].id}`, what === "page" ? say("Send page to {}", name) : say("Send link to {}", name));
      } else {
        add(what, what === "page" ? say("Send page to") : say("Send link to"));
        for (const d of list) add(`${what}:${d.id}`, d.name, what);
      }
    }
  });
}

async function activeTab() {
  const [tab] = await api.tabs.query({ active: true, lastFocusedWindow: true });
  return tab;
}

async function onApp(m) {
  if (m.type === "devices") {
    devices = m.devices;
    paint();
  } else if (m.type === "command") {
    const [tab, frame] = m.id.split(":").map(Number);
    api.tabs.sendMessage(tab, m, { frameId: frame }).catch(() => {});
  } else if (m.type === "open") {
    const tab = await api.tabs.create({ url: m.url, active: true });
    if (m.position != null || m.playing) arrivals.set(tab.id, { position: m.position, playing: m.playing, speed: m.speed });
    api.windows.update(tab.windowId, { focused: true }).catch(() => {});
  } else if (m.type === "get_active") {
    const tab = await activeTab();
    if (/^https?:/.test(tab?.url ?? "") && !tab.incognito) toApp({ type: "active", url: tab.url, title: tab.title });
  }
}

const site = (url) => {
  const h = new URL(url).hostname.replace(/^(www|m)\./, "");
  const known = {
    "youtube.com": "YouTube", "music.youtube.com": "YouTube Music", "open.spotify.com": "Spotify",
    "vimeo.com": "Vimeo", "twitch.tv": "Twitch", "netflix.com": "Netflix", "soundcloud.com": "SoundCloud",
  };
  return known[h] ?? h;
};

api.runtime.onMessage.addListener((m, sender, reply) => {
  const key = sender.tab ? `${sender.tab.id}:${sender.frameId}` : null;
  if (m.type === "player" && key && !sender.tab.incognito) {
    const p = m.player;
    // An embedded player is worth more than the page around it, if we know it.
    const embedded = sender.frameId !== 0 && !/youtube(-nocookie)?\.com\/embed\//.test(p.url);
    const url = embedded ? sender.tab.url : p.url;
    if (/^https?:/.test(url)) {
      players.set(key, { ...p, url, site: site(url), at: Date.now() });
      publish();
    }
  } else if (m.type === "gone" && key) {
    if (players.delete(key)) publish();
  } else if (m.type === "arrived" && key) {
    const a = arrivals.get(sender.tab.id);
    // Ads and trackers are frames too; the page itself gets the position.
    if (sender.frameId === 0) arrivals.delete(sender.tab.id);
    reply(sender.frameId === 0 ? a : undefined);
  } else if (m.type === "popup") {
    connect();
    activeTab().then((tab) => {
      const mine = [...players].filter(([k]) => k.startsWith(`${tab?.id}:`)).map(([id, p]) => ({ id, ...p }));
      reply({ connected: !!port, devices, tab: { url: tab?.url, title: tab?.title }, player: mine[0] });
    });
    return true;
  } else if (m.type === "continue") {
    toApp({ type: "continue_tab", id: m.id, to: m.to });
  } else if (m.type === "send_page") {
    toApp({ type: "send_page", url: m.url, title: m.title, to: m.to });
  }
});

api.tabs.onUpdated.addListener((id, change, tab) => {
  if (change.status === "complete") ensure(tab);
});

api.tabs.onRemoved.addListener((id) => {
  arrivals.delete(id);
  let changed = false;
  for (const k of players.keys()) if (k.startsWith(`${id}:`)) changed = players.delete(k) || changed;
  if (changed) publish();
});

api.contextMenus.onClicked.addListener((info, tab) => {
  const [what, to] = info.menuItemId.split(":");
  const link = what === "link";
  toApp({ type: "send_page", url: link ? info.linkUrl : tab.url, title: link ? "" : tab.title, to });
});

// If Wunoo was not running, try again every so often.
api.alarms.create("connect", { periodInMinutes: 0.5 });
api.alarms.onAlarm.addListener(connect);
api.runtime.onStartup.addListener(connect);
api.runtime.onInstalled.addListener(connect);
connect();
