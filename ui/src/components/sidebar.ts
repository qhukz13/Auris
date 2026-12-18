import { h, icon } from "../dom";
import { I } from "../icons";
import { api } from "../ipc";
import { thumb } from "../format";
import { current, go, browsePath } from "../router";
import { attempt } from "../toast";
import { prefs, redrawShell, save, move, type Shortcut } from "../preferences";
import type { Item } from "../types";
import { button, options, reorder, select, tool, type Action } from "./controls";
import { modal } from "./dialogs";

const glyphs = {
  Artwork: I.lists,
  Music: I.lists,
  Artist: I.user,
  Radio: I.radio,
  Heart: I.like,
  Play: I.play,
};
function activate(s: Shortcut) {
  if (s.route) go(s.route);
  else if (s.target) attempt(api.play(s.target));
  else if (s.action) attempt(api.player(s.action));
}
function commit() {
  save();
  redrawShell();
}
function remove(i: number) {
  if (confirm("Remove this shortcut? Your music stays in your library.")) {
    prefs.shortcuts.splice(i, 1);
    commit();
  }
}
export function fromItem(it: Item): Shortcut {
  return {
    label: it.title,
    image: thumb(it.thumbnails, 32),
    ...(it.browseId
      ? { route: browsePath(it.browseId, it.params) }
      : { target: { videoId: it.videoId, playlistId: it.playlistId } }),
  };
}
export function editShortcut(source?: Shortcut, index = -1) {
  const sources: Shortcut[] = [
    ...(source ? [source] : []),
    { label: "Liked Songs", route: "/library/liked", glyph: "Heart" },
    { label: "History", route: "/library/history" },
    { label: "Play or pause", action: "toggle", glyph: "Play" },
    { label: "Next track", action: "next" },
    { label: "Previous track", action: "previous" },
    { label: "Shuffle upcoming", action: "shuffle" },
  ];
  const input = h("input", {
    class: "input",
    placeholder: "Use source name",
    maxLength: 80,
    value: source?.label || "",
  });
  const choices = h("select", { attrs: { "aria-label": "Source" } });
  const add = (s: Shortcut) => choices.append(h("option", { text: s.label }));
  sources.forEach(add);
  const color = h("input", { type: "color", title: "Shortcut color", value: source?.color || "#39ba91" });
  const custom = h("input", { type: "checkbox", checked: !!source?.color });
  const glyph = select(Object.keys(glyphs), source?.glyph || "Artwork", "Icon", () => {});
  choices.onchange = () => {
    glyph.value = sources[choices.selectedIndex].glyph || "Artwork";
    input.placeholder = sources[choices.selectedIndex].label;
  };
  const body = h(
    "div",
    { class: "stack" },
    h("label", null, "Name", input),
    h("label", null, "Open or play", choices),
    h("small", { text: "Use the menu on an album, mix, artist or song to pin it directly." }),
    h("label", null, "Icon", glyph),
    h("div", { class: "flex" }, h("label", null, custom, " Custom accent"), color),
  );
  const { close } = modal(index < 0 ? "Add shortcut" : "Edit shortcut", body);
  body.append(
    h(
      "div",
      { class: "flex" },
      button("Cancel", close),
      button(
        "Save shortcut",
        () => {
          const s = sources[choices.selectedIndex];
          prefs.shortcuts.splice(index < 0 ? prefs.shortcuts.length : index, index < 0 ? 0 : 1, {
            ...s,
            label: input.value.trim() || s.label,
            glyph: glyph.value,
            color: custom.checked ? color.value : undefined,
          });
          close();
          commit();
        },
        "btn primary",
      ),
    ),
  );
  input.focus();
  api
    .library("playlists")
    .then((p) => {
      for (const it of p.sections.flatMap((s) => s.items))
        if (it.kind === "playlist" && it.browseId) {
          const s = fromItem(it);
          sources.push(s);
          add(s);
        }
    })
    .catch(() => {
      /* Public browsing can still pin items directly. */
    });
}
function actions(i: number): Action[] {
  const list: Action[] = [["Edit shortcut", () => editShortcut(prefs.shortcuts[i], i)]];
  const shift = (to: number) => {
    move(prefs.shortcuts, i, to);
    redrawShell();
  };
  if (i > 0) list.push(["Move up", () => shift(i - 1)]);
  if (i < prefs.shortcuts.length - 1) list.push(["Move down", () => shift(i + 1)]);
  list.push(["Remove shortcut", () => remove(i)]);
  return list;
}
export function shortcuts(editor = false) {
  const list = h("div", { class: editor ? "pin-editor" : "pins" });
  prefs.shortcuts.forEach((s, i) => {
    const pic =
      s.image && (!s.glyph || s.glyph === "Artwork")
        ? h("img", { src: s.image, width: 28, height: 28, alt: "", loading: "lazy" })
        : icon(glyphs[s.glyph as keyof typeof glyphs] || I.lists);
    const btn = h(
      "button",
      { class: "nav-link", title: s.label, onclick: () => activate(s) },
      pic,
      h("span", { class: "label", text: s.label }),
    );
    if (s.color) btn.style.color = s.color;
    const item = h("div", { class: "flex pin" }, editor && icon(I.grip), btn);
    const more = options(item, () => actions(i));
    if (editor)
      item.append(
        tool(I.edit, "Edit shortcut", () => editShortcut(s, i)),
        more,
      );
    reorder(item, "pin", i, (from, to) => {
      move(prefs.shortcuts, from, to);
      redrawShell();
    });
    list.append(item);
  });
  list.append(
    h(
      "button",
      { class: "nav-link accent", title: "Add shortcut", onclick: () => editShortcut() },
      icon(I.add),
      h("span", { class: "label", text: "Add shortcut" }),
    ),
  );
  return list;
}
export function sidebar() {
  const routes = [
    ["Home", "/home", I.home],
    ["Search", "/search", I.search],
    ["Library", "/library", I.library],
    ["Playlists", "/library/playlists", I.lists],
    ["Liked Songs", "/library/liked", I.like],
    ["Downloads", "/library/downloads", I.download],
  ];
  const nav = h(
    "nav",
    { class: "nav" },
    routes.map(([label, path, glyph]) =>
      h(
        "a",
        { class: "nav-link", title: label, href: "#" + path },
        icon(glyph),
        h("span", { class: "label", text: label }),
      ),
    ),
  );
  const el = h(
    "aside",
    { class: "sidebar" },
    h(
      "a",
      { class: "brand", href: "#/home", title: "Auris" },
      h(
        "span",
        { class: "logo" },
        [12, 24, 32, 20, 10].map((v) => h("i", { style: "height:" + v + "px" })),
      ),
      h("span", { class: "label", text: "Auris" }),
    ),
    nav,
    h(
      "div",
      { class: "pin-head flex" },
      h("strong", { class: "label", text: "Shortcuts" }),
      tool(I.more, "Manage shortcuts", () => go("/shortcuts")),
    ),
    shortcuts(),
  );
  function active() {
    const r = current();
    const index =
      r.name === "library"
        ? r.arg === "downloads"
          ? 5
          : r.arg === "liked"
            ? 4
            : r.arg === "playlists"
              ? 3
              : 2
        : r.name === "search"
          ? 1
          : r.name === "home"
            ? 0
            : -1;
    Array.from(nav.children).forEach((a, i) => a.classList.toggle("selected", index === i));
  }
  active();
  window.addEventListener("hashchange", active);
  window.addEventListener("auris-layout", () => {
    el.querySelector(".pins")?.replaceWith(shortcuts());
    document.querySelector(".pin-editor")?.replaceWith(shortcuts(true));
  });
  return el;
}
