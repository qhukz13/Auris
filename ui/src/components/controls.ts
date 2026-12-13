import { h, icon } from "../dom";
import { I } from "../icons";
import { thumb } from "../format";
import type { Thumbnail } from "../types";
export function button(text: string, click: () => void, cls = "btn") {
  return h("button", { type: "button", class: cls, text, onclick: click });
}
export function tool(path: string, title: string, click: () => void) {
  return h(
    "button",
    { type: "button", class: "icon-btn", title, attrs: { "aria-label": title }, onclick: click },
    icon(path),
  );
}
export function art(images: Thumbnail[] | undefined, width: number, cls = "art", playlist?: string) {
  function fallback() {
    if (!playlist) return h("span", { class: cls + " fallback" }, icon(I.lists));
    const initials = playlist
      .trim()
      .split(/\s+/)
      .slice(0, 2)
      .map((word) => Array.from(word)[0])
      .join("")
      .toLocaleUpperCase();
    return h(
      "span",
      { class: cls + " fallback monogram", attrs: { "aria-hidden": "true" } },
      h("span", { text: initials }),
      icon(I.lists),
    );
  }
  const src = thumb(images, width);
  return src
    ? h("img", {
        class: cls,
        alt: "",
        src,
        loading: "lazy",
        decoding: "async",
        onerror: (e: Event) => {
          const img = e.target as HTMLImageElement;
          img.replaceWith(fallback());
        },
      })
    : fallback();
}
export function pair(title: string, sub: string) {
  return h(
    "div",
    { class: "pair", title: [title, sub].filter(Boolean).join(" · ") },
    h("strong", { text: title }),
    h("small", { text: sub }),
  );
}
export function select(values: string[], value: string, label: string, change: (v: string) => void) {
  const el = h(
    "select",
    { title: label, attrs: { "aria-label": label } },
    values.map((v) => h("option", { value: v, text: v })),
  );
  el.value = value;
  el.onchange = () => change(el.value);
  return el;
}
export type Action = [string, () => void];
export function menu(anchor: HTMLElement, items: Action[], event?: MouseEvent) {
  event?.preventDefault();
  if (!items.length) return;
  const d = h("dialog", { class: "menu", attrs: { "aria-label": "Actions" } });
  items.forEach(([label, run]) =>
    d.append(
      button(
        label,
        () => {
          d.close();
          run();
        },
        "dialog-item",
      ),
    ),
  );
  const r = anchor.getBoundingClientRect();
  d.onclose = () => {
    d.remove();
    if (anchor.isConnected && !document.querySelector("dialog[open]")) anchor.focus({ preventScroll: true });
  };
  d.onclick = (e) => {
    if (e.target === d) d.close();
  };
  d.onkeydown = (e) => {
    if (!["ArrowUp", "ArrowDown"].includes(e.key)) return;
    e.preventDefault();
    const i = Array.from(d.children).indexOf(document.activeElement!);
    (d.children[(i + (e.key === "ArrowUp" ? -1 : 1) + items.length) % items.length] as HTMLElement).focus();
  };
  document.body.append(d);
  d.showModal();
  d.style.left = Math.max(4, Math.min(innerWidth - d.offsetWidth - 6, event?.clientX || r.left)) + "px";
  d.style.top = Math.max(4, Math.min(innerHeight - d.offsetHeight - 6, event?.clientY || r.bottom)) + "px";
}
export function options(el: HTMLElement, get: () => Action[]) {
  const more = tool(I.more, "More actions", () => menu(more, get()));
  el.oncontextmenu = (e) => menu(el, get(), e);
  el.addEventListener("keydown", (e) => {
    if (e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) {
      e.preventDefault();
      menu(el, get());
    }
  });
  return more;
}
export function reorder(
  el: HTMLElement,
  group: string,
  index: number,
  drop: (from: number, to: number) => void,
) {
  el.draggable = true;
  const mime = "application/x-auris-" + group;
  el.ondragstart = (e) => e.dataTransfer?.setData(mime, String(index));
  el.ondragover = (e) => {
    if (e.dataTransfer?.types.includes(mime)) {
      e.preventDefault();
      el.classList.add("drop");
    }
  };
  el.ondragleave = () => el.classList.remove("drop");
  el.ondrop = (e) => {
    el.classList.remove("drop");
    const src = e.dataTransfer?.getData(mime);
    if (!src || !Number.isSafeInteger(+src) || +src < 0) return;
    e.preventDefault();
    if (+src !== index) drop(+src, index);
  };
}
