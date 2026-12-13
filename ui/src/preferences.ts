import type { WatchTarget } from "./types";
import { toast } from "./toast";

export interface Shortcut {
  label: string;
  route?: string;
  target?: WatchTarget;
  action?: "toggle" | "next" | "previous" | "shuffle";
  image?: string;
  glyph?: string;
  color?: string;
}
export const sections = ["My Playlists", "Listen Again", "Recently Liked", "Personalized Recommendations"];
export const palettes = {
  Emerald: ["#098361", "#39ba91", "#10392d"],
  Obsidian: ["#616763", "#d5d8d6", "#343936"],
  Amethyst: ["#70518d", "#c9a6e5", "#392a48"],
  Amber: ["#966022", "#ecb66d", "#47331d"],
};
export const defaultTheme = {
  preset: "Emerald" as keyof typeof palettes,
  colors: {} as Record<string, string>,
  font: "Inter",
  size: 14,
  radius: 8,
  art: 156,
  row: 51,
  motion: true,
};
export const defaults = {
  layoutVersion: 2,
  compact: false,
  queue: true,
  left: 212,
  right: 312,
  theme: defaultTheme,
  shortcuts: [] as Shortcut[],
  pinned: [] as string[],
  recent: [] as string[],
  order: [0, 1, 2, 3],
  hidden: [] as number[],
  limits: [0, 0, 0, 0],
  modes: ["Auto", "Auto", "Auto", "Auto"],
  keys: ["Ctrl+k", "Ctrl+f", "Ctrl+,", "q"],
  views: {} as Record<string, string>,
  stream: false,
  lyricsLayout: "Synced",
  lyricsEffects: true,
  lyricsFirst: "LRCLIB (LRC)",
  lyricsVersion: 1,
  lyricsSize: "Standard",
};
const key = "auris.ui.1";
export const prefs = structuredClone(defaults);
try {
  const stored = JSON.parse(localStorage.getItem(key) ?? "{}");
  Object.assign(prefs, stored);
  if (!stored.lyricsVersion && stored.lyricsFirst === "YouTube Music")
    prefs.lyricsFirst = defaults.lyricsFirst;
  // Upgrade only the old default combination. Keep individual count overrides.
  if (!stored.layoutVersion && prefs.limits.join() === "0,0,3,3" && prefs.modes.every((m) => m === "Auto"))
    prefs.limits = [...defaults.limits];
} catch {
  /* Use in-memory preferences if storage is unavailable. */
}
export function save() {
  try {
    localStorage.setItem(key, JSON.stringify(prefs));
  } catch {
    toast("Preferences will last until this window closes.", "error");
  }
}
export function applyTheme() {
  const t = prefs.theme,
    s = document.documentElement.style;
  const [primary, action, selected] = palettes[t.preset];
  for (const prop of ["bg", "fg", "muted", "surface", "tile"]) s.removeProperty("--" + prop);
  for (const [k, v] of Object.entries({
    primary,
    action,
    selected,
    ...t.colors,
    font: t.font + ", sans-serif",
    size: t.size + "px",
    radius: t.radius + "px",
    art: t.art + "px",
    row: t.row + "px",
    motion: t.motion ? "100ms" : "0ms",
  }))
    s.setProperty("--" + k, v);
  document.documentElement.classList.toggle("show-stream", prefs.stream);
}
export function move<T>(items: T[], from: number, to: number) {
  if (from < 0 || to < 0 || Math.max(from, to) >= items.length) return;
  items.splice(to, 0, ...items.splice(from, 1));
  save();
}
export function refresh() {
  window.dispatchEvent(new Event("auris-refresh"));
}
export function redrawShell() {
  window.dispatchEvent(new Event("auris-layout"));
}
