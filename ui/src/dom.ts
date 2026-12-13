import { I } from "./icons";
// Minimal DOM builder. h("div", { class: "x", onclick: f }, child, "text")

type Child = Node | string | number | null | undefined | false | Child[];
type Props = {
  class?: string;
  text?: string;
  title?: string;
  style?: string;
  dataset?: Record<string, string>;
  attrs?: Record<string, string>;
} & { [K in `on${string}`]?: (e: any) => void } & Record<string, unknown>;

export function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props?: Props | null,
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  if (props) {
    for (const [k, v] of Object.entries(props)) {
      if (v === undefined || v === null || v === false) continue;
      if (k === "class") el.className = String(v);
      else if (k === "text") el.textContent = String(v);
      else if (k === "style") el.setAttribute("style", String(v));
      else if (k === "dataset") Object.assign(el.dataset, v as Record<string, string>);
      else if (k === "attrs")
        for (const [a, av] of Object.entries(v as Record<string, string>)) el.setAttribute(a, av);
      else if (k.startsWith("on") && typeof v === "function")
        el.addEventListener(k.slice(2), v as EventListener);
      else (el as any)[k] = v;
    }
  }
  append(el, children);
  return el;
}

function append(el: Node, children: Child[]) {
  for (const c of children) {
    if (c === null || c === undefined || c === false) continue;
    if (Array.isArray(c)) append(el, c);
    else
      el.appendChild(typeof c === "string" || typeof c === "number" ? document.createTextNode(String(c)) : c);
  }
}

export function clear(el: Element) {
  while (el.firstChild) el.removeChild(el.firstChild);
}

/** Inline SVG icon from the icon set in icons.ts. */
export function icon(path: string, cls = "icon"): SVGSVGElement {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("class", cls);
  if ([I.play, I.pause, I.next, I.prev].some((d) => d === path)) svg.classList.add("filled");
  svg.setAttribute("aria-hidden", "true");
  const p = document.createElementNS("http://www.w3.org/2000/svg", "path");
  p.setAttribute("d", path);
  svg.appendChild(p);
  return svg;
}
