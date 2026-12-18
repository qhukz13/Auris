// The complete frontend ↔ backend contract. The UI talks to the backend only through
// this module. Requests: app/src/commands.rs. Events: app/src/main.rs, session.rs.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  ContinuationKind,
  LibrarySection,
  LikeStatus,
  Page,
  PlayerAction,
  PlayerState,
  Privacy,
  Queue,
  Repeat,
  SessionInfo,
  Snapshot,
  Track,
  WatchTarget,
} from "./types";

export const api = {
  // session
  snapshot: () => invoke<Snapshot>("get_snapshot"),
  /** Startup timing marker; no effect unless the app runs with AURIS_TIMING. */
  uiReady: () => invoke<void>("ui_ready"),
  signIn: () => invoke<void>("sign_in"),
  signOut: () => invoke<void>("sign_out"),

  // pages
  home: (params?: string) => invoke<Page>("home", { params }),
  explore: () => invoke<Page>("explore"),
  library: (section: LibrarySection) => invoke<Page>("library", { section }),
  browse: (browseId: string, params?: string) => invoke<Page>("browse", { browseId, params }),
  lyrics: (videoId: string, provider: string) =>
    invoke<import("./types").Lyrics | null>("lyrics", { videoId, provider }),
  search: (query: string, params?: string) => invoke<Page>("search", { query, params }),
  continuation: (token: string, kind: ContinuationKind) => invoke<Page>("continuation", { token, kind }),

  downloads: () => invoke<Track[]>("downloads"),
  download: (track: Track) => invoke<void>("download_track", { track }),
  removeDownload: (videoId: string) => invoke<void>("remove_download", { videoId }),

  // playback
  play: (target: WatchTarget) => invoke<void>("play", { target }),
  playTracks: (tracks: Track[], start: number) => invoke<void>("play_tracks", { tracks, start }),
  enqueue: (tracks: Track[], next: boolean) => invoke<void>("enqueue", { tracks, next }),
  player: (action: PlayerAction) => invoke<void>("player", { action }),
  seek: (seconds: number) => invoke<void>("seek", { seconds }),
  setVolume: (volume: number) => invoke<void>("set_volume", { volume }),
  setRepeat: (mode: Repeat) => invoke<void>("set_repeat", { mode }),
  queueJump: (index: number) => invoke<void>("queue_jump", { index }),
  queueRemove: (index: number) => invoke<void>("queue_remove", { index }),
  queueMove: (from: number, to: number) => invoke<void>("queue_move", { from, to }),

  // library edits (signed in)
  rateSong: (videoId: string, status: LikeStatus) => invoke<void>("rate_song", { videoId, status }),
  ratePlaylist: (playlistId: string, status: LikeStatus) =>
    invoke<void>("rate_playlist", { playlistId, status }),
  libraryToggle: (token: string) => invoke<void>("library_toggle", { token }),
  playlistAdd: (playlistId: string, videoIds: string[]) =>
    invoke<void>("playlist_add", { playlistId, videoIds }),
  playlistRemove: (playlistId: string, videoId: string, setVideoId: string) =>
    invoke<void>("playlist_remove", { playlistId, videoId, setVideoId }),
  playlistCreate: (title: string, privacy: Privacy, videoIds: string[], description?: string) =>
    invoke<string>("playlist_create", { title, description, privacy, videoIds }),
  playlistDelete: (playlistId: string) => invoke<void>("playlist_delete", { playlistId }),
};

export const events = {
  /** Status, position (about once a second while playing), track, volume, errors. */
  onPlayerState: (f: (s: PlayerState) => void): Promise<UnlistenFn> =>
    listen<PlayerState>("player-state", (e) => f(e.payload)),
  /** The whole queue, whenever it changes. */
  onQueue: (f: (q: Queue) => void): Promise<UnlistenFn> => listen<Queue>("queue", (e) => f(e.payload)),
  onSession: (f: (s: SessionInfo) => void): Promise<UnlistenFn> =>
    listen<SessionInfo>("session", (e) => f(e.payload)),
};
