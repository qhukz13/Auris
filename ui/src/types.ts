// Mirror of the Rust types the backend sends (auris-core model.rs, player.rs, queue.rs,
// app/src/session.rs). Field names are camelCase on the wire. Keep in sync.

export interface Thumbnail {
  url: string;
  width: number;
  height: number;
}

export type ItemKind = "song" | "video" | "episode" | "album" | "playlist" | "artist" | "podcast" | "link";
export type LikeStatus = "like" | "dislike" | "indifferent";
export type Layout = "list" | "carousel" | "grid";

export interface Ref {
  name: string;
  id?: string;
}

export interface LibraryToggle {
  inLibrary: boolean;
  addToken: string;
  removeToken: string;
}

export interface Item {
  kind: ItemKind;
  title: string;
  subtitle: string;
  artists?: Ref[];
  album?: Ref;
  videoId?: string;
  playlistId?: string;
  browseId?: string;
  params?: string;
  durationSecs?: number;
  thumbnails?: Thumbnail[];
  explicit?: boolean;
  setVideoId?: string;
  likeStatus?: LikeStatus;
  library?: LibraryToggle;
}

export interface Section {
  title?: string;
  layout: Layout;
  items: Item[];
  continuation?: string;
  more?: Item;
}

export interface Filter {
  label: string;
  params: string;
  browseId?: string;
  selected: boolean;
}

export interface WatchTarget {
  videoId?: string;
  playlistId?: string;
  params?: string;
}

export interface Header {
  title: string;
  subtitle?: string;
  secondSubtitle?: string;
  description?: string;
  thumbnails?: Thumbnail[];
  artists?: Ref[];
  play?: WatchTarget;
  radio?: WatchTarget;
  editable?: boolean;
}

export interface Page {
  header?: Header;
  filters?: Filter[];
  sections: Section[];
  continuation?: string;
  automix?: WatchTarget;
}

export interface Track {
  videoId: string;
  title: string;
  artists?: Ref[];
  album?: Ref;
  durationSecs?: number;
  thumbnails?: Thumbnail[];
  explicit?: boolean;
  likeStatus?: LikeStatus;
}

export type Repeat = "off" | "all" | "one";
export type Status = "idle" | "loading" | "playing" | "paused" | "buffering" | "ended" | "error";

export type ErrorKind =
  | "network"
  | "sessionExpired"
  | "unplayable"
  | "premiumRequired"
  | "protocol"
  | "rejected"
  | "storage"
  | "other"
  | "invalid";

export interface PlayerError {
  kind: ErrorKind;
  message: string;
}

export interface StreamInfo {
  itag: number;
  mime: string;
  bitrateKbps: number;
  loudnessDb?: number | null;
}

export interface PlayerState {
  sampleMs?: number;
  sequence?: number;
  status: Status;
  track: Track | null;
  index: number | null;
  position: number;
  duration: number | null;
  volume: number;
  repeat: Repeat;
  stream: StreamInfo | null;
  error: PlayerError | null;
}

export interface Queue {
  tracks: Track[];
  current: number | null;
  repeat: Repeat;
  version: number;
}

export interface Account {
  name: string;
  handle?: string;
  photo?: Thumbnail[];
  premium: boolean;
}

export type SessionStatus = "signedOut" | "signingIn" | "signedIn" | "expired";

export interface SessionInfo {
  status: SessionStatus;
  account: Account | null;
  storage: "secret-service" | "file" | null;
}

export interface Snapshot {
  session: SessionInfo;
  player: PlayerState;
  queue: Queue;
}

export type LibrarySection = "playlists" | "songs" | "albums" | "artists" | "liked" | "history";
export type ContinuationKind = "browse" | "search" | "next";
export type PlayerAction = "toggle" | "play" | "pause" | "stop" | "next" | "previous" | "shuffle" | "clear";
export type Privacy = "PRIVATE" | "UNLISTED" | "PUBLIC";

/** Error thrown by every ipc call that fails. */
export interface CmdError {
  kind: ErrorKind;
  message: string;
}

export interface Lyrics {
  source: string | null;
  provider?: string;
  resultId?: string;
  fileOffset?: number;
  alternative?: Lyrics["lines"];
  instrumental?: boolean;
  lines: {
    start: number | null;
    end?: number | null;
    text: string;
    words?: { start: number; text: string; end?: number | null }[];
  }[];
}
