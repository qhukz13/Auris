// App state, fed by backend events. Views subscribe to the keys they show.
import type { PlayerState, Queue, SessionInfo } from "./types";

export interface AppState {
  session: SessionInfo;
  player: PlayerState;
  queue: Queue;
  queueOpen: boolean;
}

type Key = keyof AppState;
type Listener = (s: AppState) => void;

const listeners = new Map<Key, Set<Listener>>();

export const state: AppState = {
  session: { status: "signedOut", account: null, storage: null },
  player: {
    status: "idle",
    track: null,
    index: null,
    position: 0,
    duration: null,
    volume: 0.8,
    repeat: "off",
    stream: null,
    error: null,
  },
  queue: { tracks: [], current: null, repeat: "off", version: 0 },
  queueOpen: false,
};

export function set<K extends Key>(key: K, value: AppState[K]) {
  if (
    key === "player" &&
    (value as PlayerState).sequence != null &&
    (value as PlayerState).sequence! <= (state.player.sequence ?? -1)
  )
    return;
  state[key] = value;
  listeners.get(key)?.forEach((f) => f(state));
}

/** Call `f` now and whenever any of `keys` changes. Returns an unsubscribe function. */
export function watch(keys: Key[], f: Listener): () => void {
  for (const k of keys) {
    if (!listeners.has(k)) listeners.set(k, new Set());
    listeners.get(k)!.add(f);
  }
  f(state);
  return () => keys.forEach((k) => listeners.get(k)?.delete(f));
}
