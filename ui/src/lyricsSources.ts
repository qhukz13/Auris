import { lrc, normalize } from "./timeline";
import { api } from "./ipc";
import type { Lyrics, Track } from "./types";
import { prefs } from "./preferences";
type Entry = { expires: number; promise: Promise<Lyrics | null>; format?: string };
const cache = new Map<string, Entry>();
export function knownFormat(id: string, provider: string) {
  const entry = cache.get(provider + ":" + id);
  return entry && entry.expires > Date.now() ? entry.format : undefined;
}
function format(data: Lyrics) {
  if (data.instrumental) return "Instrumental";
  if (!timed(data)) return "Text only";
  return data.lines.some((r) => r.words?.length) ? "Word" : "Line";
}
// Keep identification evidence together with the normalized cues. An album
// match is still weaker than an exact video ID. Do not invent a numeric score.
export function describe(data: Lyrics, track?: Track | null) {
  const match =
    data.provider === "Local LRC"
      ? "User file"
      : data.provider?.startsWith("LRCLIB")
        ? "Metadata match"
        : "Video ID";
  return {
    provider: data.provider,
    attribution: data.source,
    resultId: data.resultId,
    fileOffsetMs: data.fileOffset ?? 0,
    match,
    format: format(data),
    videoId: track?.videoId,
    title: track?.title,
    artists: track?.artists?.map((a) => a.name),
    album: track?.album?.name,
    duration: track?.durationSecs,
  };
}
export function providerOrder(preferred: string, first = prefs.lyricsFirst) {
  const names = ["YouTube Music", "LRCLIB"];
  if (preferred === "LRCLIB (LRC)") return [preferred];
  if (names.includes(preferred)) return [preferred];
  if (first === "LRCLIB (LRC)") return [first, "LRCLIB", "YouTube Music"];
  return first === names[0] ? names : names.reverse();
}
export async function lookup(id: string, provider: string): Promise<Lyrics | null> {
  if (provider === "LRCLIB (LRC)") {
    const data = await lookup(id, "LRCLIB");
    if (data?.alternative) return { ...data, lines: data.alternative, alternative: undefined };
    return data && format(data) === "Line" ? data : null;
  }
  const key = provider + ":" + id,
    hit = cache.get(key);
  if (hit && hit.expires > Date.now()) return hit.promise;
  if (cache.size >= 12) cache.delete(cache.keys().next().value!);
  const entry: Entry = { expires: Date.now() + 15000, promise: api.lyrics(id, provider) };
  cache.set(key, entry);
  entry.promise.then(
    (v) => {
      entry.format = v ? format(v) : "Unavailable";
      entry.expires = Date.now() + (v ? 600000 : 30000);
    },
    () => {
      if (cache.get(key) === entry) cache.delete(key);
    },
  );
  return entry.promise;
}
export function timed(data: Lyrics) {
  return (
    data.lines.length > 0 &&
    data.lines.every(
      (l, i, a) =>
        l.start !== null && Number.isFinite(l.start) && l.start >= 0 && (!i || l.start >= a[i - 1].start!),
    )
  );
}

export function correctionKey(id: string, data: Lyrics, rows = normalize(data)) {
  const hash = rows.reduce((n, r) => (Math.imul(31, n) + (Math.round((r.start ?? 0) * 1000) | 0)) | 0, 0);
  return ["auris.offset", id, data.provider, data.resultId || "", hash].join(".");
}

export async function resolveLyrics(
  id: string,
  cancelled: () => boolean,
): Promise<{ data?: Lyrics; failed?: boolean }> {
  const choice = localStorage.getItem("auris.source." + id) || "Auto";
  if (choice === "Local LRC" || choice === "Auto") {
    const input = localStorage.getItem("auris.lrc." + id);
    if (input) {
      try {
        return { data: { ...lrc(input), provider: "Local LRC" } };
      } catch {}
    }
    if (choice === "Local LRC") return {};
  }
  let fallback: Lyrics | undefined,
    failed = false;
  for (const provider of providerOrder(choice)) {
    if (cancelled()) return {};
    try {
      const data = await lookup(id, provider);
      if (!data || (!data.lines.length && !data.instrumental)) continue;
      const candidate = { ...data, provider };
      if (timed(data) || data.instrumental) return { data: candidate };
      fallback ??= candidate;
    } catch {
      failed = true;
    }
  }
  return { data: fallback, failed };
}
