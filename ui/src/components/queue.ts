import { api } from "../ipc";
import { h, icon } from "../dom";
import { I } from "../icons";
import { names, thumb, time } from "../format";
import { watch } from "../store";

export function queuePanel(): HTMLElement {
  const list = h("ol", { class: "queue-list" });
  const el = h("aside", { class: "queue" },
    h("div", { class: "queue-head" },
      h("h2", { text: "Queue" }),
      h("button", { class: "btn small", text: "Clear", onclick: () => api.player("clear") }),
    ),
    list,
  );
  let dragFrom = -1;
  let version = -1;
  watch(["queue", "queueOpen"], (s) => {
    el.hidden = !s.queueOpen;
    if (!s.queueOpen || s.queue.version === version) return;
    version = s.queue.version;
    const q = s.queue;
    list.replaceChildren(...q.tracks.map((t, i) =>
      h("li", {
        class: "queue-item" + (i === q.current ? " current" : ""),
        draggable: true,
        ondragstart: () => { dragFrom = i; },
        ondragover: (e: DragEvent) => e.preventDefault(),
        ondrop: (e: DragEvent) => { e.preventDefault(); if (dragFrom >= 0 && dragFrom !== i) api.queueMove(dragFrom, i); dragFrom = -1; },
        ondblclick: () => api.queueJump(i),
      },
        h("img", { src: thumb(t.thumbnails, 40) ?? "", alt: "", loading: "lazy" }),
        h("div", { class: "queue-text", onclick: () => api.queueJump(i) },
          h("div", { class: "row-title", text: t.title }),
          h("div", { class: "muted", text: names(t.artists) }),
        ),
        h("span", { class: "muted", text: t.durationSecs ? time(t.durationSecs) : "" }),
        h("button", { class: "icon-btn", title: "Remove", onclick: () => api.queueRemove(i) }, icon(I.remove)),
      ),
    ));
    list.querySelector(".current")?.scrollIntoView({ block: "nearest" });
  });
  return el;
}
