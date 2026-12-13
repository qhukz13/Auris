import { api } from "../ipc";
import { h } from "../dom";
import { attempt, showError, toast } from "../toast";
import type { Item } from "../types";

export function modal(title: string, body: HTMLElement): { el: HTMLDialogElement; close: () => void } {
  const el = h("dialog", { class: "dialog" }, h("h2", { text: title }), body);
  const close = () => {
    el.close();
    el.remove();
  };
  el.addEventListener("cancel", close);
  el.addEventListener("click", (e) => {
    const r = el.getBoundingClientRect();
    if (
      e.target === el &&
      (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom)
    )
      close();
  });
  document.body.appendChild(el);
  el.showModal();
  return { el, close };
}

/** Pick one of the user's playlists (or create one) and add `videoIds` to it. */
export async function addToPlaylistDialog(videoIds: string[]) {
  const list = h("div", { class: "dialog-list" }, h("p", { class: "muted", text: "Loading playlists…" }));
  const name = h("input", { class: "input", placeholder: "New playlist name", maxLength: 150 });
  const { close } = modal(
    "Add to playlist",
    h(
      "div",
      null,
      list,
      h(
        "form",
        {
          class: "dialog-row",
          onsubmit: async (e: Event) => {
            e.preventDefault();
            if (!name.value.trim()) return;
            const id = await attempt(
              api.playlistCreate(name.value.trim(), "PRIVATE", videoIds),
              "Playlist created",
            );
            if (id) close();
          },
        },
        name,
        h("button", { class: "btn primary", type: "submit", text: "Create" }),
      ),
    ),
  );
  try {
    const page = await api.library("playlists");
    const mine: Item[] = page.sections
      .flatMap((s) => s.items)
      .filter((i) => i.kind === "playlist" && i.browseId && i.browseId !== "VLLM" && i.browseId !== "VLSE");
    list.replaceChildren(
      ...mine.map((p) =>
        h("button", {
          class: "dialog-item",
          text: p.title,
          onclick: async () => {
            try {
              await api.playlistAdd(p.browseId!, videoIds);
              toast(`Added to ${p.title}`);
              close();
            } catch (e) {
              showError(e);
            }
          },
        }),
      ),
    );
    if (!mine.length) list.replaceChildren(h("p", { class: "muted", text: "No playlists yet." }));
  } catch (e) {
    showError(e);
    close();
  }
}
