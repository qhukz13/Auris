import parse from "./vendor/clrc/parse";
import enhanced from "./vendor/clrc/parse_enhanced";
import type { Lyrics } from "./types";

export function lrc(input: string): Lyrics {
  if (input.length > 131072) throw Error("Oversized LRC");
  const text = input
    .replace(/^\uFEFF/, "")
    .replace(/\[(\d):/g, "[0$1:")
    .replace(/(\d+:\d\d\.\d)\]/g, "$10]");
  if (/[<[]\d+:[6-9]\d/.test(text)) throw Error("Invalid seconds");
  const offset = Number(text.match(/\[offset:\s*([+-]?\d+)\]/i)?.[1] || 0);
  if (!Number.isFinite(offset)) throw Error("Invalid offset");
  const seconds = (n: number) => Math.max(0, (n - offset) / 1000);
  const lines: Lyrics["lines"] = [];
  const words = text.includes("<") ? enhanced(text) : [];
  for (const [i, row] of parse(text).entries()) {
    if (row.type !== "lyric") continue;
    const start = seconds(row.startMillisecond);
    if (!Number.isFinite(start) || start > 86400) throw Error("Invalid stamp");
    const w = words[i];
    const tokens =
      w?.type === "enhanced_lyric"
        ? w.words.map((t) => ({ start: seconds(t.startMillisecond), text: t.content }))
        : undefined;
    lines.push({ start, text: row.content.replace(/<\d+:\d+(?:\.\d+)?>/g, "").trim(), words: tokens });
  }
  if (!lines.some((l) => l.text) || lines.length > 2000) throw Error("Invalid LRC");
  return { lines: lines.sort((a, b) => a.start! - b.start!), source: "Local LRC", fileOffset: offset };
}
export function normalize(data: Lyrics) {
  const out: Lyrics["lines"] = [];
  for (const line of data.lines) {
    const last = out.at(-1);
    if (line.start !== null && last && line.start === last.start) {
      if (line.text && last.text !== line.text) {
        last.text = [last.text, line.text].filter(Boolean).join("\n");
        delete last.words;
      }
      continue;
    }
    out.push({ ...line });
  }
  return out;
}
export function locate(starts: number[], position: number) {
  let lo = 0,
    hi = starts.length;
  while (lo < hi) {
    const m = (lo + hi) >> 1;
    if (starts[m] <= position) lo = m + 1;
    else hi = m;
  }
  return lo - 1;
}
export function interval(starts: number[], ends: (number | null | undefined)[], position: number) {
  const index = locate(starts, position);
  const end = ends[index];
  const sounding = index >= 0 && (end == null || position < end);
  return {
    index,
    sounding,
    next: Math.min(starts[index + 1] ?? Infinity, sounding ? (end ?? Infinity) : Infinity),
  };
}
export class PlaybackClock {
  base = 0;
  at = 0;
  running = false;
  sequence = -1;
  id = "";
  position(now: number) {
    return this.base + (this.running ? Math.min(1.6, Math.max(0, now - this.at) / 1000) : 0);
  }
  anchor(id: string, position: number, status: string, seq: number, age: number, now: number) {
    if (seq >= 0 && seq <= this.sequence) return false;
    this.id = id;
    this.sequence = seq;
    this.running = status === "playing";
    this.at = now;
    this.base = position + (this.running && age >= 0 && age < 1500 ? age / 1000 : 0);
    return true;
  }
}
export const effective = (position: number, delayMs: number) => position - delayMs / 1000;
