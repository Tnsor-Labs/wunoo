// What the core says and is told, see crates/wunoo-harmony and proto.rs in the core.

export interface Peer {
  id: string;
  name: string;
  kind: string;
  os: string;
  /** connected, offline or nearby */
  status: string;
  battery: number | null;
  charging: boolean;
  /** It may be seen through its camera. */
  camera: boolean;
  /** It is there through the internet. */
  outside: boolean;
}

export interface Player {
  id: string;
  app: string;
  title: string;
  artist: string;
  playing: boolean;
  can_next: boolean;
  can_previous: boolean;
  /** A picture, as text */
  art: string | null;
}

export interface Handoff {
  id: string;
  url: string;
  title: string;
  from: string;
  waits?: boolean;
}

export interface Line {
  /** Nobody: it was written on this phone, or here. */
  sender: string | null;
  text: string;
  time_ms: number;
}

export interface NewsAction {
  id: string;
  title: string;
  reply: boolean;
}

export interface News {
  key: string;
  app: string;
  title: string;
  text: string;
  time_ms: number;
  silent: boolean;
  is_call: boolean;
  actions: NewsAction[];
  conversation: Line[];
  icon: string | null;
}

export interface Entry {
  /** Where one looks for something: its place below that folder. */
  name: string;
  folder: boolean;
  size: number;
}

/** Any message. `t` says which one it is, and so what else is there. */
export interface Msg {
  t: string;
  players?: Player[];
  player?: string;
  action?: string;
  item?: Handoff;
  id?: string;
  ok?: boolean;
  detail?: string;
  on?: boolean;
  text?: string;
  reason?: string;
  percent?: number;
  charging?: boolean;
  n?: News;
  key?: string;
  /** ringing, active or idle */
  phase?: string;
  number?: string;
  name?: string;
  app?: string;
  path?: string;
  find?: string;
  allowed?: boolean;
  entries?: Entry[];
  more?: boolean;
  error?: string | null;
  /** A picture, as text */
  image?: string;
  may?: boolean;
  monitor?: boolean;
}

/** Anything that happens. */
export interface Told {
  e: string;
  peers?: Peer[];
  peer?: string;
  name?: string;
  code?: string;
  ok?: boolean;
  reason?: string;
  through?: string;
  msg?: Msg;
  id?: string;
  outgoing?: boolean;
  state?: string;
  title?: string;
  total?: number;
  done?: number;
  saved?: string[];
  error?: string | null;
  // What is seen of another device
  width?: number;
  height?: number;
  problem?: string;
  /** Where its pointer is, in parts of the width and height */
  pointer?: number[];
  shape?: number;
  hot?: number[];
  size?: number[];
  png?: string;
  quiet?: boolean;
  over?: boolean;
}

/** What is done on another device. `a` says what. */
export interface Act {
  a: string;
  x?: number;
  y?: number;
  x2?: number;
  y2?: number;
  dx?: number;
  dy?: number;
  vx?: number;
  vy?: number;
  button?: string;
  down?: boolean;
  text?: string;
  key?: number;
  with?: number;
}

export interface OneFile {
  name: string;
  size: number;
  fd: number;
}

/** Any question. `do` says which one it is. */
export interface Ask {
  do: string;
  peer?: string;
  text?: string;
  matches?: boolean;
  msg?: Msg;
  files?: OneFile[];
  id?: string;
  name?: string;
  item?: Handoff;
  camera?: boolean;
  width?: number;
  height?: number;
  surface?: string;
  on?: boolean;
  act?: Act;
  art?: string;
}

export interface Config {
  data_dir: string;
  download_dir: string;
  name: string;
  kind: string;
  os: string;
}
