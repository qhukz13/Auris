import { api } from "../ipc";
import { h, icon } from "../dom";
import { I } from "../icons";
import { names, thumb, time } from "../format";
import { options, tool } from "./controls";
import { togglePanel, trackActions } from "./queue";
import { browsePath, go } from "../router";
import { state, watch } from "../store";
import { attempt, showError } from "../toast";
import type { Repeat } from "../types";

export function playerBar(): HTMLElement {
  const art = h("img", { class: "pb-art", alt: "" });
  const title = h("div", { class: "pb-title" });
  const artist = h("div", { class: "pb-artist muted" });
  const like = h("button", { class: "icon-btn", title: "Like" }, icon(I.like));
  const prev = h(
    "button",
    { class: "icon-btn", title: "Previous", onclick: () => attempt(api.player("previous")) },
    icon(I.prev),
  );
  const play = h(
    "button",
    { class: "icon-btn play", title: "Play/Pause", onclick: () => attempt(api.player("toggle")) },
    icon(I.play),
  );
  const next = h(
    "button",
    { class: "icon-btn", title: "Next", onclick: () => attempt(api.player("next")) },
    icon(I.next),
  );
  const shuffle = h(
    "button",
    { class: "icon-btn", title: "Shuffle upcoming", onclick: () => attempt(api.player("shuffle")) },
    icon(I.shuffle),
  );
  const repeat = h("button", { class: "icon-btn", title: "Repeat" }, icon(I.repeat));
  const pos = h("span", { class: "pb-time muted" });
  const dur = h("span", { class: "pb-time muted" });
  const seek = h("input", {
    class: "seek",
    type: "range",
    min: "0",
    max: "1",
    step: "0.1",
    value: "0",
    attrs: { "aria-label": "Seek" },
  });
  const vol = h("input", {
    class: "volume",
    type: "range",
    min: "0",
    max: "1",
    step: "0.01",
    attrs: { "aria-label": "Volume" },
  });
  const queueBtn = h("button", { class: "icon-btn", title: "Queue", onclick: togglePanel }, icon(I.panel));
  const status = h("div", { class: "pb-status muted" });

  let dragging = false;
  seek.addEventListener("input", () => {
    dragging = true;
    pos.textContent = time(Number(seek.value));
  });
  seek.addEventListener("change", () => {
    dragging = false;
    attempt(api.seek(Number(seek.value)));
  });
  let frame = 0;
  vol.addEventListener("input", () => {
    if (!frame)
      frame = requestAnimationFrame(() => {
        frame = 0;
        attempt(api.setVolume(Number(vol.value)));
      });
  });
  repeat.onclick = () => {
    const order: Repeat[] = ["off", "all", "one"];
    attempt(api.setRepeat(order[(order.indexOf(state.player.repeat) + 1) % 3]));
  };
  like.onclick = async () => {
    const t = state.player.track;
    if (!t) return;
    try {
      await api.rateSong(t.videoId, t.likeStatus === "like" ? "indifferent" : "like");
    } catch (e) {
      showError(e);
    }
  };

  const actions = h("div", { class: "flex" });
  actions.append(options(actions, () => (state.player.track ? trackActions(state.player.track) : [])));
  let unmuted = 0.8;
  const mute = tool(I.volume, "Mute or unmute", () => {
    const v = state.player.volume;
    if (v) unmuted = v;
    attempt(api.setVolume(v ? 0 : unmuted));
  });
  const el = h(
    "footer",
    { class: "playerbar" },
    h(
      "div",
      { class: "pb-now" },
      h("button", { class: "plain", title: "Now Playing", onclick: () => go("/now") }, art),
      h("div", { class: "pb-text" }, title, artist),
      like,
      actions,
    ),
    h(
      "div",
      { class: "pb-center" },
      h("div", { class: "pb-controls" }, shuffle, prev, play, next, repeat),
      h("div", { class: "pb-seek" }, pos, seek, dur),
    ),
    h(
      "div",
      { class: "pb-right" },
      status,
      mute,
      vol,
      tool(I.queue, "Manage queue", () => go("/queue")),
      queueBtn,
    ),
  );

  let lastTrack: string | null | undefined = null; // null: not rendered yet
  let lastStatus = "",
    lastRepeat = "",
    lastVolume = -1;
  watch(["player", "session", "queueOpen"], (s) => {
    const p = s.player;
    const t = p.track;
    el.classList.toggle("empty", !t);
    if (t?.videoId !== lastTrack) {
      lastTrack = t?.videoId;
      document
        .querySelectorAll<HTMLElement>(".content .row[data-video]")
        .forEach((row) => row.classList.toggle("playing", !!lastTrack && row.dataset.video === lastTrack));
      const src = thumb(t?.thumbnails, 56);
      if (src) art.src = src;
      else art.removeAttribute("src");
      title.textContent = t?.title ?? "Nothing playing";
      artist.replaceChildren(
        ...(t?.artists ?? []).flatMap((a, i) => [
          i ? ", " : "",
          a.id ? h("a", { href: "#" + browsePath(a.id), text: a.name }) : a.name,
        ]),
      );
      if (t && !t.artists?.length) artist.textContent = names(t.artists);
    }
    like.hidden = !t || s.session.status !== "signedIn";
    like.classList.toggle("active", t?.likeStatus === "like");
    actions.hidden = !t;
    queueBtn.classList.toggle("active", s.queueOpen);
    if (lastStatus !== p.status)
      play.replaceChildren(
        icon(p.status === "playing" || p.status === "buffering" || p.status === "loading" ? I.pause : I.play),
      );
    play.classList.toggle("busy", p.status === "loading" || p.status === "buffering");
    lastStatus = p.status;
    if (lastRepeat !== p.repeat) repeat.replaceChildren(icon(p.repeat === "one" ? I.repeatOne : I.repeat));
    lastRepeat = p.repeat;
    repeat.classList.toggle("active", p.repeat !== "off");
    repeat.title = `Repeat: ${p.repeat}`;
    const d = p.duration ?? 0;
    seek.max = String(d || 1);
    if (!dragging) {
      seek.value = String(Math.min(p.position, d || 1));
      pos.textContent = time(p.position);
    }
    if (dur.textContent !== time(p.duration)) dur.textContent = time(p.duration);
    if (document.activeElement !== vol && Number(vol.value) !== p.volume) vol.value = String(p.volume);
    if (lastVolume !== p.volume) {
      mute.replaceChildren(icon(p.volume ? I.volume : I.mute));
      lastVolume = p.volume;
    }
    const message =
      p.status === "error" && p.error
        ? p.error.kind === "sessionExpired" && s.session.status !== "signedIn"
          ? "Sign in to play music"
          : p.error.message
        : p.status === "buffering"
          ? "Buffering…"
          : p.status === "loading"
            ? "Loading…"
            : p.stream
              ? `${p.stream.mime.split(";")[0].replace("audio/", "")} ${p.stream.bitrateKbps} kbps`
              : "";
    if (status.textContent !== message) {
      status.textContent = message;
      status.title = message;
    }
    status.classList.toggle(
      "stream",
      !!p.stream && p.status !== "error" && p.status !== "loading" && p.status !== "buffering",
    );
    status.classList.toggle("error", p.status === "error");
  });
  return el;
}
