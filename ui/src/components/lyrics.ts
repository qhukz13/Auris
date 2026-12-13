import { prefs } from "../preferences";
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
    "Return to live line",
    () => {
      follow.hidden = true;
      body.classList.remove("reading");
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
  let original: Lyrics | undefined;
  const approximate = button(
    "Auto-scroll",
    () => {
      if (!original) return;
      if (times.length) {
        show(original);
        return;
      }
      const duration = state.player.duration || state.player.track?.durationSecs;
      if (!duration) return;
      const rows = original.lines.filter((row) => row.text.trim());
      if (!rows.length) return;
      // A reading aid only. No timing data is written to the song or to disk.
      show(
        {
          source: original.source,
          lines: rows.map((row, i) => ({ ...row, start: (duration * i) / rows.length })),
        },
        true,
      );
    },
    "link",
  );
  approximate.title = "Follow song progress approximately. The provider supplied no timestamps.";
  approximate.hidden = true;
  const element = h(
    "section",
    { class: "lyrics" },
    h("div", { class: "between" }, label, follow, approximate, reset, local, file),
    body,
  );
  element.classList.toggle("simple", !prefs.lyricsEffects);
  element.classList.toggle("large", prefs.lyricsSize === "Large");
  let frame = 0;
  function cancel() {
    cancelAnimationFrame(frame);
    frame = 0;
  }
  function center(animate = true) {
    cancel();
    if (!follow.hidden || !times.length || !body.clientHeight) return;
    const row = body.children[Math.max(0, active)] as HTMLElement;
    if (!row) return;
    const from = body.scrollTop;
    const delta = row.offsetTop + (row.offsetHeight - body.clientHeight) / 2 - from;
    if (
      !animate ||
      !prefs.lyricsEffects ||
      getComputedStyle(body).getPropertyValue("--motion").trim() === "0ms" ||
      Math.abs(delta) > body.clientHeight * 2
    ) {
      body.scrollTop = from + delta;
      return;
    }
    const start = performance.now();
    const duration = Math.max(
      100,
      Math.min(320, ((times[active + 1] ?? Infinity) - state.player.position) * 750),
    );
    function move(now: number) {
      const t = Math.max(0, Math.min(1, (now - start) / duration));
      body.scrollTop = from + delta * (1 - (1 - t) ** 3);
      if (t < 1) frame = requestAnimationFrame(move);
      else frame = 0;
    }
    frame = requestAnimationFrame(move);
  }
  function mark(index: number, on: boolean) {
    for (let i = Math.max(0, index - 2); i <= index + 2 && i < times.length; i++) {
      const row = body.children[i] as HTMLElement;
      if (on) row.dataset.distance = String(Math.abs(i - index));
      else delete row.dataset.distance;
      if (i === index) {
        if (on) row.setAttribute("aria-current", "true");
        else row.removeAttribute("aria-current");
      }
    }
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
    const initial = active < 0;
    mark(active, false);
    active = lo - 1;
    mark(active, true);
    if (follow.hidden) center(!initial);
  }
  function pause() {
    if (!times.length) return;
    cancel();
    follow.hidden = false;
    body.classList.add("reading");
  }
  body.onwheel = pause;
  body.ontouchstart = pause;
  body.onpointerdown = (e) => {
    if (e.target === body) pause();
  };

  body.addEventListener("focusin", (e) => {
    if ((e.target as Element).matches(".line:focus-visible")) pause();
  });
  body.onkeydown = (e) => {
    if (["PageUp", "PageDown", "ArrowUp", "ArrowDown", "Home", "End"].includes(e.key)) pause();
    if (e.key === "Escape" && !follow.hidden) {
      e.preventDefault();
      follow.click();
    }
  };
  const stop = watch(["player"], sync);
  const observer = new ResizeObserver(() => {
    if (follow.hidden) center(false);
  });
  observer.observe(body);
  signal.addEventListener(
    "abort",
    () => {
      cancel();
      stop();
      observer.disconnect();
    },
    { once: true },
  );
  function show(data: Lyrics, estimated = false) {
    cancel();
    reset.hidden = data.source !== "Local LRC";
    active = -1;
    follow.hidden = true;
    body.classList.remove("reading");
    body.scrollTop = 0;
    const timed = data.lines.every((l, i, a) => l.start !== null && (!i || l.start >= a[i - 1].start!));
    times = timed ? data.lines.map((l) => l.start!) : [];
    if (!estimated) original = timed ? undefined : data;
    approximate.hidden = !original || !(state.player.duration || state.player.track?.durationSecs);
    approximate.textContent = estimated ? "Text only" : "Auto-scroll";
    label.textContent = estimated ? "Estimated" : timed ? "Synced lyrics" : "Text only";
    body.classList.toggle("timed", timed);
    body.replaceChildren(
      ...data.lines.map(({ text, start }) =>
        timed
          ? button(
              text || "♪",
              () => {
                follow.hidden = true;
                body.classList.remove("reading");
                attempt(api.seek(start!)).then(() => {
                  if (!signal.aborted) center();
                });
              },
              "line",
            )
          : h("p", { class: "line", text: text || "\u00a0" }),
      ),
    );
    if (data.source) body.append(h("small", { class: "credit", text: data.source }));
    if (timed) mark(-1, true);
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
    original = undefined;
    approximate.hidden = true;
    const token = ++revision;
    cancel();
    times = [];
    active = -1;
    follow.hidden = true;
    body.classList.remove("reading");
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
