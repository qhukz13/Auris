import "../styles/lyrics.css";
import { h } from "../dom";
import { api } from "../ipc";
import { state, watch } from "../store";
import { attempt, toast } from "../toast";
import type { Lyrics } from "../types";
import { button } from "./controls";

function lrc(input: string): Lyrics {
  const lines: { start: number; text: string }[] = [];
  const offset = Number(input.match(/\[offset:([+-]?\d+)\]/i)?.[1] || 0) / 1000;
  for (const row of input.split(/\r?\n/)) {
    const stamp = /\[(\d{1,3}):([0-5]\d(?:\.\d+)?)\]/g;
    const text = row.replace(stamp, "").trim();
    for (const m of row.matchAll(stamp))
      if (text) lines.push({ start: Math.max(0, +m[1] * 60 + Number(m[2]) - offset), text });
  }
  if (!lines.length || lines.length > 2000) throw Error();
  return { lines: lines.sort((a, b) => a.start - b.start), source: "Local LRC" };
}

export function lyricsPanel(signal: AbortSignal) {
  let id: string | undefined,
    revision = 0,
    active = -1,
    times: number[] = [];
  const body = h("div", { class: "verse", tabIndex: 0, attrs: { "aria-label": "Song lyrics" } });
  const label = h("small", { text: "Lyrics" });
  const follow = button(
    "Resume sync",
    () => {
      follow.hidden = true;
      center();
    },
    "link",
  );
  const file = h("input", { type: "file", accept: ".lrc", hidden: true });
  const local = button("Open LRC", () => file.click(), "link");
  const reset = button(
    "Use original",
    () => {
      try {
        localStorage.removeItem("auris.lrc." + id);
      } catch {
        toast("Couldn’t remove local lyrics.", "error");
        return;
      }
      load();
    },
    "link",
  );
  const element = h(
    "section",
    { class: "lyrics" },
    h("div", { class: "between" }, label, follow, reset, local, file),
    body,
  );
  function center() {
    const row = body.children[active] as HTMLElement | undefined;
    if (!row || !body.clientHeight) return;
    body.scrollTo({
      top: row.offsetTop + row.offsetHeight / 2 - body.clientHeight * 0.42,
      behavior: getComputedStyle(body).getPropertyValue("--motion").trim() === "0ms" ? "auto" : "smooth",
    });
  }
  function sync() {
    if (!times.length || signal.aborted || state.player.track?.videoId !== id) return;
    let lo = 0,
      hi = times.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (times[mid] <= state.player.position) lo = mid + 1;
      else hi = mid;
    }
    if (active === lo - 1) return;
    body.children[active]?.classList.remove("current");
    active = lo - 1;
    body.children[active]?.classList.add("current");
    if (follow.hidden) {
      if (active < 0) body.scrollTop = 0;
      else center();
    }
  }
  function pause() {
    if (times.length) follow.hidden = false;
  }
  body.onwheel = pause;
  body.ontouchstart = pause;
  body.onkeydown = pause;
  const stop = watch(["player"], sync);
  const observer = new ResizeObserver(() => {
    if (follow.hidden) center();
  });
  observer.observe(body);
  signal.addEventListener(
    "abort",
    () => {
      stop();
      observer.disconnect();
    },
    { once: true },
  );
  function show(data: Lyrics) {
    reset.hidden = data.source !== "Local LRC";
    active = -1;
    follow.hidden = true;
    body.scrollTop = 0;
    const timed = data.lines.every((l, i, a) => l.start !== null && (!i || l.start >= a[i - 1].start!));
    times = timed ? data.lines.map((l) => l.start!) : [];
    label.textContent = timed ? "Synced lyrics" : "Lyrics";
    body.classList.toggle("timed", timed);
    body.replaceChildren(
      ...data.lines.map(({ text, start }) =>
        timed
          ? button(
              text || "♪",
              () => {
                follow.hidden = true;
                attempt(api.seek(start!));
              },
              "line",
            )
          : h("p", { class: "line", text: text || "\u00a0" }),
      ),
    );
    if (data.source) body.append(h("small", { class: "credit", text: data.source }));
    sync();
  }
  file.onchange = async () => {
    const f = file.files?.[0],
      track = id;
    file.value = "";
    if (!f || !track) return;
    try {
      if (f.size > 128 * 1024) throw Error();
      const input = await f.text();
      if (signal.aborted || track !== id) return;
      const data = lrc(input);
      ++revision;
      show(data);
      try {
        localStorage.setItem("auris.lrc." + track, input);
      } catch {
        toast("Lyrics loaded for this view only.");
      }
    } catch {
      toast("Choose a timed LRC file under 128 KB.", "error");
    }
  };
  async function load() {
    const token = ++revision;
    times = [];
    active = -1;
    follow.hidden = true;
    reset.hidden = true;
    element.hidden = !id;
    if (!id) return;
    body.classList.remove("timed");
    label.textContent = "Lyrics";
    body.replaceChildren(h("p", { class: "muted", text: "Loading lyrics…" }));
    body.scrollTop = 0;
    try {
      const input = localStorage.getItem("auris.lrc." + id);
      if (input) {
        show(lrc(input));
        return;
      }
    } catch {}
    try {
      const data = await api.lyrics(id);
      if (token !== revision || signal.aborted) return;
      if (data?.lines.length) show(data);
      else body.replaceChildren(h("p", { class: "muted", text: "No lyrics available for this track." }));
    } catch {
      if (token === revision && !signal.aborted)
        body.replaceChildren(h("p", { text: "Couldn’t load lyrics." }), button("Retry", load, "link"));
    }
  }
  return {
    element,
    center,
    setTrack(track?: string) {
      if (track !== id || !revision) {
        id = track;
        load();
      }
    },
  };
}
