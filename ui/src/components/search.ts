import { h, icon } from "../dom";
import { I } from "../icons";
import { api } from "../ipc";
import { enqueueButtons } from "./queue";
import { names, toTrack } from "../format";
import { current, go, searchPath } from "../router";
import { prefs } from "../preferences";
import { art, pair } from "./controls";
import { open } from "./page";

export function topSearch() {
  const field = h("input", {
    type: "search",
    placeholder: "Search songs, artists, albums and playlists",
    attrs: { "aria-label": "Search music", "aria-controls": "music-preview", autocomplete: "off" },
  });
  const preview = h("div", { id: "music-preview", class: "music-preview", hidden: true });
  const form = h("form", { class: "music-search" }, icon(I.search), field, preview);
  let timer = 0,
    revision = 0;
  function close() {
    clearTimeout(timer);
    ++revision;
    preview.hidden = true;
    preview.replaceChildren();
  }
  function submit(query: string) {
    close();
    field.blur();
    const path = query ? searchPath(query) : "/search";
    if (location.hash === "#" + path) window.dispatchEvent(new Event("auris-refresh"));
    else go(path);
  }
  function choice(run: () => void, ...children: (Node | string)[]) {
    return h(
      "button",
      {
        type: "button",
        class: "preview-result",
        onclick: () => {
          close();
          run();
        },
      },
      ...children,
    );
  }
  function show() {
    close();
    const query = field.value.trim();
    const token = revision;
    const matches = prefs.recent
      .filter((x) => x.toLocaleLowerCase().includes(query.toLocaleLowerCase()))
      .slice(0, query ? 2 : 5);
    for (const name of matches) preview.append(choice(() => submit(name), icon(I.history), name));
    if (query) {
      preview.append(choice(() => submit(query), icon(I.search), "Search for “" + query + "”"));
      const status = h("small", { class: "preview-status", text: "Searching…", attrs: { role: "status" } });
      preview.append(status);
      timer = window.setTimeout(async () => {
        try {
          const page = await api.search(query);
          if (token !== revision) return;
          const seen = new Set<string>();
          for (const section of page.sections) {
            for (const it of section.items) {
              const id = it.browseId || it.videoId || it.playlistId;
              if (!id || seen.has(id)) continue;
              seen.add(id);
              const result = choice(
                () => open(it),
                art(it.thumbnails, 36, "art", it.kind === "playlist" ? it.title : undefined),
                pair(it.title, names(it.artists) || it.subtitle || it.kind),
              );
              const track = toTrack(it);
              preview.append(
                track ? h("div", { class: "preview-track" }, result, enqueueButtons(track)) : result,
              );
              if (seen.size === 5) break;
            }
            if (seen.size === 5) break;
          }
          if (seen.size) status.remove();
          else status.textContent = "No matches found";
        } catch {
          if (token === revision) status.textContent = "Preview unavailable. Press Enter to retry in Search.";
        }
      }, 350);
    }
    preview.hidden = !preview.childElementCount;
  }
  function sync() {
    close();
    const route = current();
    field.value = route.name === "search" ? route.query.get("q") || "" : "";
  }
  field.oninput = (e) => {
    if (!(e as InputEvent).isComposing) show();
  };
  field.addEventListener("compositionend", show);
  field.onfocus = (e) => {
    if (!field.value && !preview.contains(e.relatedTarget as Node | null)) show();
  };
  form.onsubmit = (e) => {
    e.preventDefault();
    submit(field.value.trim());
  };
  form.addEventListener("focusout", (e) => {
    if (!form.contains(e.relatedTarget as Node | null)) close();
  });
  field.onclick = () => {
    if (preview.hidden) show();
  };
  preview.onmousedown = (e) => e.preventDefault();
  form.onkeydown = (e) => {
    if (e.isComposing) return;
    if (e.key === "Escape") {
      e.preventDefault();
      field.focus();
      close();
      return;
    }
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    if (preview.hidden) show();
    const items = [field, ...preview.querySelectorAll<HTMLButtonElement>(".preview-result")];
    const active = document.activeElement;
    const index = items.indexOf(
      (active?.closest(".preview-track")?.querySelector(".preview-result") ?? active) as HTMLInputElement,
    );
    e.preventDefault();
    items[(index + (e.key === "ArrowUp" ? -1 : 1) + items.length) % items.length].focus();
  };
  window.addEventListener("hashchange", sync);
  sync();
  return form;
}
