import { common, wantAgent } from '@kit.AbilityKit';
import { backgroundTaskManager } from '@kit.BackgroundTasksKit';
import { batteryInfo, deviceInfo, pasteboard } from '@kit.BasicServicesKit';
import { fileIo as fs, picker } from '@kit.CoreFileKit';
import { display } from '@kit.ArkUI';
import { connection } from '@kit.NetworkKit';
import { notificationManager } from '@kit.NotificationKit';
import { preferences } from '@kit.ArkData';
import { util } from '@kit.ArkTS';
import core from 'libwunoo_harmony.so';
import { Along } from './Along';
import { Call, callOf, Chats } from './News';
import { Ringer } from './Ringer';
import { say } from './Say';
import { Sight, World } from './Sight';
import { Ask, Config, Entry, Handoff, Msg, OneFile, Peer, Player, Told } from './Told';

/** A question whether the same number is shown on both devices. */
export interface Code {
  peer: string;
  name: string;
  code: string;
}

export interface Arrival {
  from: string;
  item: Handoff;
}

/** What is on its way from one device to another, neither of them this one. */
interface Passing {
  from: string;
  to: string;
  title: string;
  at: number;
}

/** A folder of another device, as far as it has told. */
export interface Folder {
  on: string;
  path: string;
  find: string;
  /** Nothing until it has answered. */
  entries: Entry[] | null;
  more: boolean;
  problem: string;
}

/** Where it is, below what that device shares. */
export function placeOf(f: Folder, e: Entry): string {
  return f.path === '' ? e.name : `${f.path}/${e.name}`;
}

/** Such as 3.4 MB. */
export function amount(bytes: number): string {
  let n = bytes;
  let unit = 'B';
  for (const u of ['kB', 'MB', 'GB', 'TB']) {
    if (n < 1000) {
      break;
    }
    n /= 1000;
    unit = u;
  }
  return `${n < 10 && unit !== 'B' ? n.toFixed(1) : Math.round(n)} ${unit}`;
}

const OVER: string[] = ['done', 'failed', 'cancelled'];

export function isOver(t: Told): boolean {
  return OVER.includes(t.state ?? '');
}

function wordsOf(e: Error): string {
  const m = e.message;
  return m.charAt(0).toUpperCase() + m.substring(1);
}

/** All that the app knows, and all it can do. There is one. */
@ObservedV2
export class Wunoo {
  @Trace peers: Peer[] = [];
  /** Which devices there are. Until then nobody is told that there are none. */
  @Trace known: boolean = false;
  /** What plays on the others, by device. */
  @Trace plays: Map<string, Player[]> = new Map();
  @Trace transfers: Told[] = [];
  @Trace toast: string = '';
  @Trace code: Code | null = null;
  @Trace pairs: boolean = false;
  @Trace wrong: string = '';
  @Trace arrival: Arrival | null = null;
  /** The device that lets this one ring. */
  @Trace rings: string = '';
  @Trace name: string = deviceInfo.marketName;
  @Trace link: string = '';
  /** What others copy can be pasted here. */
  @Trace pastes: boolean = true;
  /** Cards take the colour of the cover. */
  @Trace covers: boolean = false;
  /** Goes on through the internet where the other devices are not near, if one of them has a way in. */
  @Trace anywhere: boolean = false;
  /** Edges around everything, and no pale words. The system has a setting for that, but tells it only to its own apps. */
  @Trace strong: boolean = false;
  /** The letters of the system are so large that little fits beside each other. */
  @Trace large: boolean = false;
  @Trace calls: Call[] = [];
  /** What is looked at. */
  @Trace sight: Sight | null = null;
  /** It plays what another device does. */
  @Trace along: Along | null = null;
  /** Another device would like to show its screen here: that device, and the number of it. */
  @Trace offered: Msg | null = null;
  @Trace offeredBy: string = '';
  @Trace folder: Folder | null = null;
  /** Small pictures of what is in it, by place. */
  @Trace previews: Map<string, string> = new Map();
  readonly chats: Chats = new Chats((peer: string, msg: Msg) => this.send(peer, msg));

  private context: common.UIAbilityContext | null = null;
  private seen: boolean = false;
  private stays: boolean = false;
  private runs: boolean = false;
  private kept: preferences.Preferences | null = null;
  private ringer: Ringer = new Ringer();
  private net: connection.NetConnection | null = null;
  private clears: number = 0;
  private waiting: string = '';
  private cards: Map<string, string[]> = new Map();
  /** What was asked for to be given on, by the device that has it. */
  private passing: Map<string, Passing> = new Map();
  /** And what was given on, until that one says whether it plays. */
  private passed: Map<string, Passing> = new Map();

  get paired(): Peer[] {
    return this.peers.filter(p => p.status !== 'nearby');
  }

  /** No other device is paired yet. */
  get alone(): boolean {
    return this.known && this.paired.length === 0;
  }

  get nearby(): Peer[] {
    return this.peers.filter(p => p.status === 'nearby');
  }

  get online(): Peer[] {
    return this.peers.filter(p => p.status === 'connected');
  }

  nameOf(id: string): string {
    return this.peers.find(p => p.id === id)?.name ?? say("the other device");
  }

  private ask(what: Ask): string | boolean | null {
    return JSON.parse(core.ask(JSON.stringify(what))) as string | boolean | null;
  }

  // Its life

  /** How large the letters are that somebody chose in the settings of the system. */
  lettersAre(scale: number | undefined): void {
    this.large = (scale ?? 1) >= 1.3;
  }

  start(context: common.UIAbilityContext): void {
    this.context = context;
    if (this.runs) {
      return;
    }
    const gets = context.filesDir + '/received';
    try {
      this.kept = preferences.getPreferencesSync(context, { name: 'settings' });
      this.name = this.kept.getSync('name', this.name) as string;
      this.pastes = this.kept.getSync('pastes', true) as boolean;
      this.covers = this.kept.getSync('covers', false) as boolean;
      this.anywhere = this.kept.getSync('anywhere', false) as boolean;
      this.strong = this.kept.getSync('strong', false) as boolean;
      this.chats.on = this.kept.getSync('news', false) as boolean;
      if (!fs.accessSync(gets)) {
        fs.mkdirSync(gets);
      }
    } catch (e) {
      console.warn(`the settings cannot be read: ${(e as Error).message}`);
    }
    const c: Config = {
      data_dir: context.filesDir + '/core',
      download_dir: gets,
      name: this.name,
      kind: deviceInfo.deviceType === 'tablet' ? 'tablet' : deviceInfo.deviceType === '2in1' ? 'laptop' : 'phone',
      os: 'HarmonyOS'
    };
    try {
      core.start(JSON.stringify(c), (said: string) => this.hear(JSON.parse(said) as Told));
      this.runs = true;
      this.ask({ do: 'away', on: this.anywhere });
      const all: Ask = { do: 'peers' };
      this.peers = JSON.parse(core.ask(JSON.stringify(all))) as Peer[];
      this.known = true;
    } catch (e) {
      this.tell(say("Wunoo could not start: {}", wordsOf(e as Error)));
      return;
    }
    this.net = connection.createNetConnection();
    this.net.register(() => {
      // It says nothing before that.
    });
    this.net.on('netAvailable', () => {
      this.ask({ do: 'awake' });
    });
    notificationManager.requestEnableNotification(context).catch(() => {
      // Then there are none.
    });
    if (this.waiting !== '') {
      this.pairWith(this.waiting);
      this.waiting = '';
    }
  }

  /** Whether somebody sees the app. */
  see(on: boolean): void {
    this.seen = on;
    if (on) {
      if (this.runs) {
        this.ask({ do: 'awake' });
        this.tellBattery('');
      }
    } else {
      this.stay();
    }
  }

  /** HarmonyOS lets an app go on while it is not seen, if it says what for. It shows that to its user. */
  private async stay(): Promise<void> {
    const context = this.context;
    if (context === null || this.paired.length === 0) {
      return;
    }
    try {
      const agent = await wantAgent.getWantAgent({
        wants: [{ bundleName: context.abilityInfo.bundleName, abilityName: context.abilityInfo.name }],
        actionType: wantAgent.OperationType.START_ABILITY,
        requestCode: 0
      });
      const modes = this.along === null ? ['multiDeviceConnection'] : ['multiDeviceConnection', 'audioPlayback'];
      if (this.stays) {
        try {
          await backgroundTaskManager.updateBackgroundRunning(context, modes);
          return;
        } catch (e) {
          // It was ended meanwhile, so it begins again.
        }
      }
      await backgroundTaskManager.startBackgroundRunning(context, modes, agent);
      this.stays = true;
    } catch (e) {
      console.warn(`it sleeps while it is not seen: ${(e as Error).message}`);
    }
  }

  end(): void {
    this.ringer.stop();
    this.along?.end();
    this.along = null;
    if (this.runs) {
      core.stop();
      this.runs = false;
    }
  }

  // Saying something

  send(peer: string, msg: Msg): boolean {
    return this.runs && this.ask({ do: 'send', peer: peer, msg: msg }) === true;
  }

  /** And says so if it cannot. */
  trySend(peer: string, msg: Msg): boolean {
    const ok = this.send(peer, msg);
    if (!ok) {
      this.tell(say("{} is not reachable right now", this.nameOf(peer)));
    }
    return ok;
  }

  tell(text: string): void {
    this.toast = text;
    clearTimeout(this.clears);
    this.clears = setTimeout(() => {
      this.toast = '';
    }, Math.max(4000, text.length * 70));
  }

  private tellBattery(peer: string): void {
    const msg: Msg = {
      t: 'battery',
      percent: batteryInfo.batterySOC,
      charging: batteryInfo.chargingStatus === batteryInfo.BatteryChargeState.ENABLE || batteryInfo.chargingStatus === batteryInfo.BatteryChargeState.FULL
    };
    for (const p of this.online) {
      if (peer === '' || p.id === peer) {
        this.send(p.id, msg);
      }
    }
  }

  rename(to: string): void {
    const name = to.trim();
    if (name === '') {
      return;
    }
    this.name = name;
    this.keep('name', name);
    this.ask({ do: 'set_name', name: name });
  }

  setCovers(on: boolean): void {
    this.covers = on;
    this.keep('covers', on);
  }

  setAnywhere(on: boolean): void {
    this.anywhere = on;
    this.keep('anywhere', on);
    this.ask({ do: 'away', on: on });
  }

  setStrong(on: boolean): void {
    this.strong = on;
    this.keep('strong', on);
  }

  /** The colour of a card with this cover, and that at its foot. Nothing if it has none, or if nobody wants that. */
  cardOf(art: string | null | undefined): string[] {
    if (!this.covers || !art) {
      return [];
    }
    let card = this.cards.get(art);
    if (card === undefined) {
      const said = this.ask({ do: 'card', art: art }) as string | null;
      card = said === null ? [] : said.split(' ');
      if (this.cards.size > 50) {
        this.cards.clear();
      }
      this.cards.set(art, card);
    }
    return card;
  }

  setPastes(on: boolean): void {
    this.pastes = on;
    this.keep('pastes', on);
  }

  /** Whether messages of the other phones are shown here. */
  setNews(on: boolean): void {
    this.chats.on = on;
    this.keep('news', on);
    this.online.forEach(p => this.send(p.id, { t: 'news_ask', on: on }));
    if (!on) {
      this.chats.all = [];
      this.chats.open = '';
    }
  }

  private keep(what: string, is: string | boolean): void {
    this.kept?.putSync(what, is);
    this.kept?.flush();
  }

  // Pairing

  /** A link, or an address on this network. */
  pairWith(text: string): void {
    if (!this.runs) {
      this.waiting = text;
      return;
    }
    this.wrong = '';
    try {
      this.ask({ do: 'pair_with', text: text });
      this.pairs = true;
    } catch (e) {
      this.wrong = wordsOf(e as Error);
    }
  }

  pair(p: Peer): void {
    this.wrong = '';
    this.pairs = true;
    this.ask({ do: 'pair', peer: p.id });
  }

  confirm(matches: boolean): void {
    const c = this.code;
    if (c === null) {
      return;
    }
    this.ask({ do: 'confirm', peer: c.peer, matches: matches });
    this.code = null;
    this.pairs = matches;
  }

  unpair(p: Peer): void {
    this.ask({ do: 'unpair', peer: p.id });
  }

  makeLink(): void {
    this.link = this.ask({ do: 'link' }) as string;
  }

  closeLink(): void {
    this.link = '';
    this.ask({ do: 'close_link' });
  }

  // What plays, and links

  control(on: string, p: Player, action: string): void {
    this.trySend(on, { t: 'media_command', player: p.id, action: action });
  }

  continueHere(on: string, p: Player): void {
    this.passing.delete(on);
    this.trySend(on, { t: 'handoff_request', player: p.id });
  }

  /** What plays on one goes on on another. They need not know each other. */
  pass(on: string, p: Player, to: string): void {
    this.passing.set(on, { from: on, to: to, title: p.title, at: Date.now() });
    if (!this.trySend(on, { t: 'handoff_request', player: p.id })) {
      this.passing.delete(on);
    }
  }

  /** Whether it was for another device. Then it is on its way there. */
  private passOn(peer: string, item: Handoff): boolean {
    const way = this.passing.get(peer);
    this.passing.delete(peer);
    if (way === undefined || Date.now() - way.at > 20000) {
      return false;
    }
    item.from = this.nameOf(peer);
    way.title = item.title;
    this.passed.set(item.id, way);
    if (!this.trySend(way.to, { t: 'handoff', item: item })) {
      this.passed.delete(item.id);
      this.send(peer, { t: 'handoff_result', id: item.id, ok: false, detail: say("{} is not reachable right now", this.nameOf(way.to)) });
    }
    return true;
  }

  private opened(peer: string, m: Msg): void {
    const ok = m.ok === true;
    if (!ok) {
      this.tell(m.detail !== undefined && m.detail !== '' ? m.detail : say("{} could not open it", this.nameOf(peer)));
    }
    const id = m.id ?? '';
    const way = this.passed.get(id);
    if (way === undefined || way.to !== peer) {
      return;
    }
    this.passed.delete(id);
    if (ok) {
      this.tell(say("Continuing {} on {}", way.title, this.nameOf(peer)).replace('  ', ' '));
    }
    // Only now does the first one pause.
    this.send(way.from, { t: 'handoff_result', id: id, ok: ok, detail: m.detail ?? '' });
  }

  async open(a: Arrival): Promise<void> {
    this.arrival = null;
    const link = this.ask({ do: 'open', item: a.item }) as string | null;
    let ok = false;
    if (link !== null && this.context !== null) {
      try {
        await this.context.openLink(link);
        ok = true;
      } catch (e) {
        console.warn(`nothing opens it: ${(e as Error).message}`);
      }
    }
    const why = link === null ? say("{} refused to open that kind of link", this.name) : say("{} has no app for this link", this.name);
    this.send(a.from, { t: 'handoff_result', id: a.item.id, ok: ok, detail: ok ? '' : why });
    if (!ok) {
      this.tell(why);
    }
  }

  ring(on: string): void {
    if (this.trySend(on, { t: 'ring', on: true })) {
      this.tell(say("{} is ringing", this.nameOf(on)));
    }
  }

  found(): void {
    if (this.rings !== '') {
      this.send(this.rings, { t: 'ring', on: false });
    }
    this.rings = '';
    this.ringer.stop();
  }

  /** A text that was copied here can be pasted there. */
  give(text: string, to: Peer): void {
    if (this.trySend(to.id, { t: 'clipboard', text: text.substring(0, 1000000) })) {
      this.tell(say("Copied on {}", to.name));
    }
  }

  // Files

  async sendFiles(to: Peer): Promise<void> {
    try {
      const uris = await new picker.DocumentViewPicker(this.context!).select();
      const files: OneFile[] = [];
      for (const uri of uris) {
        const f = fs.openSync(uri, fs.OpenMode.READ_ONLY);
        // The core closes it.
        files.push({ name: f.name, size: fs.statSync(f.fd).size, fd: f.fd });
      }
      if (files.length > 0) {
        this.ask({ do: 'send_files', peer: to.id, files: files });
      }
    } catch (e) {
      this.tell(wordsOf(e as Error));
    }
  }

  cancel(t: Told): void {
    this.ask({ do: 'cancel', id: t.id });
  }

  clear(): void {
    this.transfers = this.transfers.filter(t => !isOver(t));
  }

  /** To where the user wants it. Until then only this app sees it. */
  async save(t: Told): Promise<void> {
    try {
      const saved = (t.saved ?? []).filter(p => !fs.statSync(p).isDirectory());
      const names = saved.map(p => p.substring(p.lastIndexOf('/') + 1));
      const uris = await new picker.DocumentViewPicker(this.context!).save({ newFileNames: names });
      for (let i = 0; i < uris.length; i++) {
        const to = fs.openSync(uris[i], fs.OpenMode.READ_WRITE | fs.OpenMode.TRUNC);
        try {
          await fs.copyFile(saved[i], to.fd);
        } finally {
          fs.closeSync(to);
        }
      }
    } catch (e) {
      this.tell(wordsOf(e as Error));
    }
  }

  // One sound on several devices

  private playAlong(id: string, peer: string): void {
    this.noLongerAlong();
    if (this.ask({ do: 'along', peer: peer, id: id }) !== true) {
      return;
    }
    const a = new Along(id, peer);
    this.along = a;
    if (this.context !== null) {
      a.show(this.context, this.nameOf(peer), () => {
        if (this.along === a) {
          this.noLongerAlong();
        }
      });
    }
    if (!this.seen) {
      this.stay();
    }
  }

  noLongerAlong(): void {
    const a = this.along;
    if (a === null) {
      return;
    }
    this.along = null;
    this.ask({ do: 'close', id: a.id });
    a.end();
    if (!this.seen) {
      this.stay();
    }
  }

  // Seeing its screen

  /** The screen of that device, or what its camera sees. `offer`: it wants to show it. */
  look(peer: string, camera: boolean, offer: string = ''): void {
    this.sight?.close();
    const world: World = {
      ask: what => this.ask(what),
      send: (to, msg) => this.send(to, msg),
      tell: text => this.tell(text),
      nameOf: id => this.nameOf(id),
      gone: () => {
        this.sight = null;
      }
    };
    const s = new Sight(world, offer !== '' ? offer : util.generateRandomUUID(), peer, camera, offer !== '');
    const d = display.getDefaultDisplaySync();
    this.sight = s;
    if (!s.begin(d.width, d.height)) {
      s.close();
      this.tell(say("{} is not reachable right now", this.nameOf(peer)));
    }
  }

  answerOffer(yes: boolean): void {
    const id = this.offered?.id ?? '';
    this.offered = null;
    if (yes) {
      this.look(this.offeredBy, false, id);
    } else {
      this.send(this.offeredBy, { t: 'screen_end', id: id, reason: '' });
    }
  }

  // Looking through another device

  browse(on: string, path: string, find: string): void {
    this.previews.clear();
    this.folder = { on: on, path: path, find: find, entries: null, more: false, problem: '' };
    this.trySend(on, { t: 'folder_ask', path: path, find: find });
  }

  /** One folder up, or out of it. */
  up(): void {
    const f = this.folder;
    if (f === null) {
      return;
    }
    if (f.find !== '') {
      this.browse(f.on, f.path, '');
    } else if (f.path !== '') {
      this.browse(f.on, f.path.substring(0, Math.max(0, f.path.lastIndexOf('/'))), '');
    } else {
      this.folder = null;
    }
  }

  preview(e: Entry): void {
    const f = this.folder;
    if (f === null || e.folder || !/\.(jpe?g|png|webp|gif|heic|heif|bmp|mp4|mov|mkv|webm|pdf)$/i.test(e.name) || this.previews.has(placeOf(f, e))) {
      return;
    }
    this.previews.set(placeOf(f, e), '');
    this.send(f.on, { t: 'preview_ask', path: placeOf(f, e) });
  }

  fetch(e: Entry): void {
    const f = this.folder;
    if (f !== null && this.trySend(f.on, { t: 'file_want', path: placeOf(f, e) })) {
      this.tell(say("Getting {} from {}", e.name.substring(e.name.lastIndexOf('/') + 1), this.nameOf(f.on)));
    }
  }

  private listed(peer: string, m: Msg): void {
    const f = this.folder;
    if (f === null || f.on !== peer || f.path !== m.path || f.find !== (m.find ?? '')) {
      return;
    }
    const kind = this.peers.find(p => p.id === peer)?.kind;
    const why = m.allowed === true ? m.error ?? '' : kind === 'phone' || kind === 'tablet'
      ? say("Allow \"All files\" in Wunoo's settings on {} first", this.nameOf(peer))
      : say("Choose a folder to share in Wunoo's settings on {} first", this.nameOf(peer));
    this.folder = { on: f.on, path: f.path, find: f.find, entries: m.entries ?? [], more: m.more === true, problem: why };
  }

  // What comes in

  private notify(title: string, text: string): void {
    if (this.seen) {
      return;
    }
    notificationManager.publish({
      id: Date.now() % 1000000,
      content: { notificationContentType: notificationManager.ContentType.NOTIFICATION_CONTENT_BASIC_TEXT, normal: { title: title, text: text } }
    }).catch(() => {
      // They are not allowed.
    });
  }

  private hear(t: Told): void {
    const peer = t.peer ?? '';
    switch (t.e) {
      case 'peers':
        this.peers = t.peers ?? [];
        this.chats.only(this.paired.map(p => p.id));
        break;
      case 'connected':
        this.tellBattery(peer);
        this.send(peer, { t: 'media', players: [] });
        this.chats.connected(peer);
        if (this.folder !== null && this.folder.on === peer && this.folder.entries === null) {
          this.send(peer, { t: 'folder_ask', path: this.folder.path, find: this.folder.find });
        }
        break;
      case 'disconnected':
        this.plays.delete(peer);
        this.passing.delete(peer);
        this.calls = this.calls.filter(c => c.peer !== peer);
        this.chats.disconnected(peer);
        if (this.offeredBy === peer) {
          this.offered = null;
        }
        if (this.rings === peer) {
          this.rings = '';
          this.ringer.stop();
        }
        break;
      case 'sight':
        if (t.over === true && this.along?.id === t.id) {
          this.noLongerAlong();
        }
        if (this.sight?.id === t.id) {
          this.sight?.told(t);
        }
        break;
      case 'joined':
        this.tell(say("{} joined your devices, through {}", t.name ?? '', t.through ?? ''));
        break;
      case 'pair_code':
        this.code = { peer: peer, name: t.name ?? '', code: t.code ?? '' };
        this.pairs = true;
        break;
      case 'pair_finished':
        this.code = null;
        this.pairs = false;
        this.link = '';
        this.wrong = t.ok === true ? '' : t.reason ?? '';
        if (t.ok === true) {
          this.tell(say("Paired with {}", t.name ?? ''));
        }
        break;
      case 'transfer':
        this.moved(t);
        break;
      case 'message':
        if (t.msg !== undefined) {
          this.told(peer, t.msg);
        }
        break;
      default:
        break;
    }
  }

  private moved(t: Told): void {
    const at = this.transfers.findIndex(o => o.id === t.id);
    if (at >= 0) {
      this.transfers[at] = t;
    } else {
      this.transfers.unshift(t);
      this.transfers.splice(50);
    }
    if (t.state === 'done') {
      this.notify(t.title ?? '', t.outgoing === true ? say("To {}", this.nameOf(t.peer ?? '')) : say("From {}", this.nameOf(t.peer ?? '')));
    }
  }

  private told(peer: string, m: Msg): void {
    switch (m.t) {
      case 'media':
        this.plays.set(peer, m.players ?? []);
        break;
      case 'handoff':
        if (m.item !== undefined && !this.passOn(peer, m.item)) {
          const a: Arrival = { from: peer, item: m.item };
          if (this.seen && m.item.waits !== true) {
            this.open(a);
          } else {
            this.arrival = a;
            this.notify(m.item.title === '' ? say("Open the link") : m.item.title, say("From {}", this.nameOf(peer)));
          }
        }
        break;
      case 'handoff_request':
        this.send(peer, { t: 'problem', text: say("Nothing is playing on {}", this.name) });
        break;
      case 'handoff_result':
        this.opened(peer, m);
        break;
      case 'clipboard':
        if (this.pastes) {
          pasteboard.getSystemPasteboard().setData(pasteboard.createData(pasteboard.MIMETYPE_TEXT_PLAIN, m.text ?? '')).catch(() => {
            // Then it stays as it was.
          });
        }
        break;
      case 'ring':
        if (m.on === true) {
          this.rings = peer;
          this.ringer.start().catch(() => {
            // The page says it anyway.
          });
        } else if (this.rings === peer) {
          this.rings = '';
          this.ringer.stop();
        }
        break;
      case 'notification_posted':
        if (m.n !== undefined && this.chats.posted(peer, m.n)) {
          this.notify(m.n.title, m.n.text);
        }
        break;
      case 'notification_removed':
        this.chats.removed(peer, m.key ?? '');
        break;
      case 'reply_done':
        this.chats.answered(peer, m.key ?? '', m.text ?? '', m.ok === true);
        break;
      case 'call': {
        const c = callOf(peer, m);
        this.calls = this.calls.filter(o => o.peer !== peer).concat(c === undefined ? [] : [c]);
        break;
      }
      case 'folder':
        this.listed(peer, m);
        break;
      case 'preview':
        if (this.folder?.on === peer && m.path !== undefined && this.previews.has(m.path)) {
          this.previews.set(m.path, m.image ?? '');
        }
        break;
      // Nobody can look through this one yet.
      case 'folder_ask':
        this.send(peer, { t: 'folder', path: m.path, find: m.find ?? '', allowed: false });
        break;
      case 'photos_ask':
        this.send(peer, { t: 'photos', allowed: false });
        break;
      case 'screen_ask':
        this.send(peer, { t: 'screen_end', id: m.id, reason: say("{} cannot show its screen yet", this.name) });
        break;
      case 'camera_ask':
        this.send(peer, { t: 'screen_end', id: m.id, reason: say("{} cannot lend its camera yet", this.name) });
        break;
      case 'screen_offer':
        this.offered = m;
        this.offeredBy = peer;
        this.notify(say("{} shows you its screen", this.nameOf(peer)), '');
        break;
      case 'screen_hands':
        if (this.sight?.id === m.id) {
          this.sight?.hands(m.on === true);
        }
        break;
      case 'screen_sound':
        if (this.sight?.id === m.id) {
          this.sight?.sound(m.may === true, m.on === true);
        }
        break;
      case 'play_along':
        this.playAlong(m.id ?? '', peer);
        break;
      case 'screen_end':
        if (this.along?.id === m.id && this.along?.peer === peer) {
          this.noLongerAlong();
        }
        if (this.offered?.id === m.id) {
          this.offered = null;
        }
        if (this.sight?.id === m.id && this.sight?.peer === peer) {
          this.sight?.close();
          if (m.reason !== undefined && m.reason !== '') {
            this.tell(m.reason);
          }
        }
        break;
      case 'problem':
        this.passing.delete(peer);
        this.tell(m.text ?? '');
        break;
      default:
        break;
    }
  }
}

export const wunoo: Wunoo = new Wunoo();
