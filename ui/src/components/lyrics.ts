import { prefs } from "../preferences";
import "../styles/lyrics.css";
import { h } from "../dom";
import { api } from "../ipc";
import { state, watch } from "../store";
import { attempt } from "../toast";
import type { Lyrics } from "../types";
import { button } from "./controls";

import { effective, interval, normalize, PlaybackClock } from "../timeline";
import { describe, resolveLyrics, correctionKey, timed as hasTiming } from "../lyricsSources";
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
  let ends: (number | null | undefined)[] = [],
    rows: Lyrics["lines"] = [],
    delay = 0,
    offsetKey = "",
    sounding = false,
    wordIndex = -1;
  const probe = (window as Window & { aurisCueTrace?: unknown[] }).aurisCueTrace;
  const debug = localStorage.getItem("auris.lyrics.debug") === "1";
  let details: ReturnType<typeof describe> | undefined;
  function trace(event: string) {
    if (probe && probe.length < 300)
      probe.push([
        event,
        performance.now(),
        arrival,
        state.player.position,
        age,
        clock(),
        active,
        times[active],
        delay,
        offsetKey,
      ]);
    if (debug)
      console.debug("Auris lyrics", {
        event,
        now: performance.now(),
        arrival,
        backend: state.player.position,
        ageMs: age,
        estimated: clock(),
        active,
        start: times[active],
        delay,
        offsetKey,
        details,
        id,
      });
  }
  const element = h("section", { class: "lyrics" }, h("div", { class: "between" }, label, follow), body);
  element.classList.toggle("simple", !prefs.lyricsEffects);
  element.classList.toggle("large", prefs.lyricsSize === "Large");
  const anchor = new PlaybackClock();
  let arrival = 0,
    age = 0,
    cueTimer = 0;
  const clock = () => anchor.position(performance.now());
  function onPlayer() {
    const p = state.player;
    arrival = performance.now();
    age = p.sampleMs ? Date.now() - p.sampleMs : 0;
    anchor.anchor(p.track?.videoId ?? "", p.position, p.status, p.sequence ?? -1, age, arrival);
    trace("arrival");
    sync();
  }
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
      Math.min(240, ((times[active + 1] ?? Infinity) - effective(clock(), delay)) * 650),
    );
    function move(now: number) {
      const t = Math.max(0, Math.min(1, (now - start) / duration));
      body.scrollTop = from + delta * (1 - (1 - t) ** 3);
      if (t < 1) frame = requestAnimationFrame(move);
      else {
        frame = 0;
        trace("settled");
      }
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
    clearTimeout(cueTimer);
    if (
      !times.length ||
      signal.aborted ||
      document.hidden ||
      state.player.track?.videoId !== id ||
      !body.clientHeight
    )
      return;
    const pos = effective(clock(), delay);
    const { index, sounding: live, next } = interval(times, ends, pos);
    const changed = index !== active;
    if (changed || sounding !== live) {
      const initial = active < 0;
      if (wordIndex >= 0) body.children[active]?.children[wordIndex]?.classList.remove("sung");
      wordIndex = -1;
      mark(active, false);
      active = index;
      sounding = live;
      mark(active, true);
      if (!live && index >= 0) body.children[index].removeAttribute("aria-current");
      body.classList.toggle("interlude", !live);
      trace("activation");
      if (changed && follow.hidden) center(!initial);
    }
    let deadline = next;
    const words = rows[index]?.words;
    if (live && words?.length) {
      let current = -1;
      for (let i = 0; i < words.length; i++) {
        const w = words[i];
        if (w.start > pos) {
          deadline = Math.min(deadline, w.start);
          break;
        }
        if (w.end == null || pos < w.end) {
          current = i;
          deadline = Math.min(deadline, w.end ?? Infinity);
        }
      }
      if (current !== wordIndex) {
        body.children[index].children[wordIndex]?.classList.remove("sung");
        body.children[index].children[current]?.classList.add("sung");
        wordIndex = current;
      }
    }
    if (anchor.running && Number.isFinite(deadline) && performance.now() - anchor.at < 1600)
      cueTimer = window.setTimeout(sync, Math.max(1, Math.ceil((deadline - pos) * 1000)));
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

  document.addEventListener("visibilitychange", sync, { signal });
  const stop = watch(["player"], onPlayer);
  const observer = new ResizeObserver(() => {
    sync();
    if (follow.hidden) center(false);
  });
  observer.observe(body);
  signal.addEventListener(
    "abort",
    () => {
      cancel();
      clearTimeout(cueTimer);
      stop();
      observer.disconnect();
    },
    { once: true },
  );
  function show(data: Lyrics) {
    cancel();
    clearTimeout(cueTimer);
    active = -1;
    sounding = false;
    wordIndex = -1;
    follow.hidden = true;
    body.classList.remove("reading", "interlude");
    rows = normalize(data);
    const timed = hasTiming(data);
    times = timed ? rows.map((l) => l.start!) : [];
    ends = rows.map((l) => l.end);
    offsetKey = correctionKey(id!, data, rows);
    delay = Number(localStorage.getItem(offsetKey)) || 0;
    details = describe(data, state.player.track);
    label.textContent = details.provider + " · " + details.format;
    label.title = [data.source, details.match].filter(Boolean).join(" · ");
    body.classList.toggle("timed", timed);
    body.replaceChildren(
      ...rows.map(({ text, start, words }) => {
        if (!timed) return h("p", { class: "line", text: text || " " });
        const line = button(
          text || "♪",
          () => {
            follow.hidden = true;
            body.classList.remove("reading");
            attempt(api.seek(Math.max(0, start! + delay / 1000)));
          },
          "line",
        );
        if (words?.length) line.replaceChildren(...words.map((w) => h("span", { text: w.text })));
        return line;
      }),
    );
    if (data.instrumental) body.append(h("p", { text: "Instrumental recording" }));
    if (data.source) body.append(h("small", { class: "credit", text: data.source }));
    body.scrollTop = 0;
    if (timed) mark(-1, true);
    sync();
    trace("source");
  }
  async function load() {
    clearTimeout(cueTimer);
    cancel();
    const token = ++revision,
      track = id;
    times = [];
    rows = [];
    ends = [];
    details = undefined;
    offsetKey = "";
    delay = 0;
    active = -1;
    follow.hidden = true;
    element.hidden = !track;
    if (!track) return;
    body.classList.remove("timed", "reading", "interlude");
    label.textContent = "Loading…";
    body.replaceChildren();
    const { data, failed } = await resolveLyrics(track, () => signal.aborted || token !== revision);
    if (signal.aborted || token !== revision) return;
    if (data) return show(data);
    label.textContent = failed ? "Lookup failed" : "Unavailable";
    body.replaceChildren(
      h("p", { text: "No lyrics from this source. Choose another source in Settings → Lyrics." }),
      button("Retry", load, "link"),
    );
  }
  return {
    element,
    setTrack(track?: string) {
      if (track !== id || !revision) {
        id = track;
        load();
      }
    },
  };
}
