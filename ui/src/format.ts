import type { Ref, Thumbnail, Track, Item } from "./types";

export function time(secs: number | null | undefined): string {
  if (secs === null || secs === undefined || !isFinite(secs)) return "–:––";
  const s = Math.max(0, Math.floor(secs));
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
  const mm = h ? String(m).padStart(2, "0") : String(m);
  return `${h ? h + ":" : ""}${mm}:${String(r).padStart(2, "0")}`;
}

/** Smallest thumbnail at least `px` CSS pixels wide (device pixels considered). */
export function thumb(list: Thumbnail[] | undefined, px: number): string | undefined {
  if (!list || list.length === 0) return undefined;
  const want = px * (window.devicePixelRatio || 1);
  return (list.find((t) => t.width >= want) ?? list[list.length - 1]).url;
}

export function names(refs: Ref[] | undefined): string {
  return (refs ?? []).map((r) => r.name).join(", ");
}

export function toTrack(i: Item): Track | null {
  if (!i.videoId) return null;
  return { videoId: i.videoId, title: i.title, artists: i.artists, album: i.album, durationSecs: i.durationSecs, thumbnails: i.thumbnails, explicit: i.explicit, likeStatus: i.likeStatus };
}
