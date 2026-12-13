import { api } from "../ipc";
import { h, icon } from "../dom";
import { I } from "../icons";
import { names, time } from "../format";
import { browsePath, current, go } from "../router";
import { state, watch, set } from "../store";
import { attempt } from "../toast";
import { prefs, save } from "../preferences";
import { art, button, options, pair, reorder, tool, type Action } from "./controls";
import { editShortcut } from "./sidebar";
import { addToPlaylistDialog } from "./dialogs";
import type { Track } from "../types";

export function togglePanel() {
  if (current().name === "queue") {
    prefs.queue = true;
    save();
    set("queueOpen", true);
    history.back();
    return;
  }
  if (["settings", "account", "shortcuts"].includes(current().name)) {
    go("/queue");
    return;
  }
  prefs.queue = !prefs.queue;
  save();
  set("queueOpen", prefs.queue);
}
export function trackActions(t: Track): Action[] {
  const list: Action[] = [
    ["Play next", () => attempt(api.enqueue([t], true), "Playing next")],
    ["Add to queue", () => attempt(api.enqueue([t], false), "Added to queue")],
    ["Start song radio", () => attempt(api.play({ videoId: t.videoId }))],
  ];
  list.push([
    "Pin song radio",
    () => editShortcut({ label: t.title + " radio", target: { videoId: t.videoId }, glyph: "Radio" }),
  ]);
  if (state.session.status === "signedIn")
    list.push(["Add to playlist", () => addToPlaylistDialog([t.videoId])]);
  for (const a of t.artists || []) if (a.id) list.push(["View " + a.name, () => go(browsePath(a.id!))]);
  if (t.album?.id) list.push(["View album", () => go(browsePath(t.album!.id!))]);
  return list;
}
function trackInfo(t: Track, large: boolean) {
  const like = tool(I.like, t.likeStatus === "like" ? "Remove like" : "Like", () =>
    attempt(api.rateSong(t.videoId, t.likeStatus === "like" ? "indifferent" : "like")),
  );
  like.classList.toggle("active", t.likeStatus === "like");
  const menuHost = h("div", { class: "flex" });
  menuHost.append(
    state.session.status === "signedIn" ? like : "",
    options(menuHost, () => trackActions(t)),
  );
  const refs = [...(t.artists || []), ...(t.album ? [t.album] : [])];
  return h(
    "div",
    { class: "track-info stack" },
    h(
      "button",
      {
        class: "plain",
        title: large ? "Open queue" : "Now Playing",
        onclick: () => go(large ? "/queue" : "/now"),
      },
      art(t.thumbnails, large ? 420 : 256, "hero"),
    ),
    h(
      "div",
      { class: "between" },
      h(
        "div",
        null,
        h("h2", { text: t.title, title: t.title }),
        h(
          "div",
          { class: "muted" },
          refs.flatMap((r, i) => [
            i ? " · " : "",
            r.id ? h("a", { text: r.name, href: "#" + browsePath(r.id) }) : r.name,
          ]),
        ),
      ),
      menuHost,
    ),
  );
}
export async function nowPlaying(signal: AbortSignal) {
  const { lyricsPanel } = await import("./lyrics");
  if (signal.aborted) return h("div");
  const cover = h("div", { class: "cover-column" });
  const lyrics = lyricsPanel(signal);
  const stage = h("div", { class: "stage" }, cover, lyrics.element);
  const switcher = h("div", { class: "lyrics-modes" });
  function layout(mode: string) {
    stage.classList.toggle("minimal", mode === "Minimal");
    stage.classList.toggle("lyric-focus", mode === "Lyrics focus");
    for (const child of switcher.children)
      child.setAttribute("aria-pressed", String(child.textContent === mode));
    lyrics.center();
  }
  for (const name of ["Synced", "Lyrics focus", "Minimal"])
    switcher.append(button(name, () => layout(name), "plain"));
  layout(prefs.lyricsLayout);
  let key = "";
  const dispose = watch(["player", "session"], () => {
    const t = state.player.track;
    const next = [t?.videoId, t?.likeStatus, state.session.status].join(":");
    if (next === key) return;
    key = next;
    switcher.hidden = !t;
    cover.replaceChildren(t ? trackInfo(t, true) : h("p", { class: "empty", text: "Nothing playing yet." }));
    lyrics.setTrack(t?.videoId);
  });
  signal.addEventListener("abort", dispose, { once: true });
  return h(
    "div",
    { class: "now-page" },
    h(
      "div",
      { class: "between" },
      switcher,
      tool(I.remove, "Exit Now Playing", () => history.back()),
    ),
    stage,
  );
}
function entries(full: boolean, offset = 0) {
  const q = state.queue,
    first = (q.current ?? -1) + 1,
    height = full ? 60 : 30;
  const list = h("div", { class: "queue-items" });
  const jump = (i: number) => {
    const next = entries(full, i);
    list.replaceWith(next);
    next.scrollIntoView({ block: "start" });
    next.querySelector<HTMLButtonElement>(".queue-item button")?.focus({ preventScroll: true });
  };
  if (offset) list.append(button("Previous tracks", () => jump(Math.max(0, offset - height))));
  if (full && q.current !== null && !offset) {
    const t = q.tracks[q.current];
    if (t)
      list.append(
        h("h3", { text: "Playing now" }),
        h("div", { class: "flex" }, art(t.thumbnails, 48), pair(t.title, names(t.artists))),
      );
  }
  list.append(
    h(
      "div",
      { class: "between" },
      h(
        "h3",
        { text: "Up next" },
        h("small", { class: "queue-count", text: String(Math.max(0, q.tracks.length - first)) }),
      ),
      full
        ? button("Clear queue", () => {
            if (confirm("Stop playback and clear the entire queue?")) attempt(api.player("clear"));
          })
        : tool(I.queue, "Manage queue", () => go("/queue")),
    ),
  );
  if (first >= q.tracks.length) list.append(h("p", { class: "empty", text: "Nothing queued" }));
  const move = (a: number, b: number) => {
    if (q.version === state.queue.version) attempt(api.queueMove(a, b));
  };
  q.tracks.slice(first + offset, first + offset + height).forEach((t, n) => {
    const i = n + first + offset;
    const row = h(
      "div",
      { class: "queue-item" },
      full && icon(I.grip),
      art(t.thumbnails, 40),
      h(
        "button",
        { class: "plain grow", onclick: () => attempt(api.queueJump(i)) },
        pair(t.title, names(t.artists)),
      ),
      h("small", { text: t.durationSecs ? time(t.durationSecs) : "" }),
    );
    const more = options(row, () => {
      const items: Action[] = [];
      if (i > first) items.push(["Play next", () => move(i, first)], ["Move up", () => move(i, i - 1)]);
      if (i + 1 < q.tracks.length) items.push(["Move down", () => move(i, i + 1)]);
      items.push(
        [
          "Remove from queue",
          () => {
            if (q.version === state.queue.version) attempt(api.queueRemove(i));
          },
        ],
        ...trackActions(t).slice(2),
      );
      return items;
    });
    row.append(more);
    reorder(row, "queue-" + q.version, i, move);
    list.append(row);
  });
  if (first + offset + height < q.tracks.length)
    list.append(button("Next tracks", () => jump(offset + height), "link"));
  return list;
}
export function queueView() {
  return h(
    "div",
    { class: "queue-page" },
    h(
      "div",
      { class: "between" },
      h("h1", { text: "Queue" }),
      button("Back", () => history.back()),
    ),
    entries(true),
  );
}
export function queuePanel() {
  const panel = h("aside", { class: "queue" });
  const info = h("div");
  const list = h("div");
  panel.append(info, list);
  let route = current().name;
  let version = -1,
    track = "",
    mode = "";
  function update() {
    const full = route === "queue",
      now = route === "now";
    const open = state.queueOpen && !full && !["settings", "shortcuts", "account"].includes(route);
    const layout = full ? "full" : !open ? "hidden" : now ? "now" : "sidebar";
    const t = state.player.track;
    const key = [t?.videoId, t?.likeStatus, state.session.status, layout].join(":");
    if (track === key && mode === layout && version === state.queue.version) return;
    panel.hidden = !open;
    document.documentElement.classList.toggle("with-queue", open);

    if (key !== track || mode !== layout) {
      track = key;
      info.replaceChildren(
        h(
          "div",
          { class: "between" },
          h("h3", { text: now ? "Queue" : "Now Playing" }),
          tool(I.remove, "Close panel", togglePanel),
        ),
      );
      if (open && !now)
        info.append(
          t ? trackInfo(t, false) : h("p", { class: "empty", text: "Choose a song to start listening." }),
        );
    }
    if (version !== state.queue.version || mode !== layout) {
      version = state.queue.version;
      if (open) list.replaceChildren(entries(false));
      else list.replaceChildren();
      if (full) document.querySelector(".queue-page .queue-items")?.replaceWith(entries(true));
    }
    mode = layout;
  }
  watch(["queue", "player", "session"], update);
  watch(["queueOpen"], () => {
    mode = "";
    update();
  });
  window.addEventListener("hashchange", () => {
    route = current().name;
    update();
  });
  return panel;
}
