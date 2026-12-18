import { topSearch } from "./components/search";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/components.css";
import { api, events } from "./ipc";
import { h } from "./dom";
import { I } from "./icons";
import { current, go, searchPath } from "./router";
import { state, set } from "./store";
import { stopLoading } from "./components/page";
import { buildView, errorView } from "./views";
import { sidebar } from "./components/sidebar";
import { playerBar } from "./components/playerbar";
import { queuePanel, togglePanel } from "./components/queue";
import { button, tool } from "./components/controls";
import { modal } from "./components/dialogs";
import { attempt, showError } from "./toast";
import { prefs, applyTheme, save } from "./preferences";

const content = h("main", { class: "content" });
let active: AbortController | undefined;
let reported = false;
async function render() {
  stopLoading();
  active?.abort();
  active = new AbortController();
  const { signal } = active,
    r = current();
  content.replaceChildren(h("div", { class: "loading", text: "Loading…", attrs: { "aria-busy": "true" } }));
  try {
    const view = await buildView(r, signal);
    if (signal.aborted) return;
    content.replaceChildren(view);
    content.scrollTop = 0;
    if (r.name === "search" && !r.query.has("q"))
      document.querySelector<HTMLInputElement>(".music-search input")?.focus();
    if (!reported) {
      reported = true;
      requestAnimationFrame(() => api.uiReady().catch(showError));
    }
  } catch (e) {
    if (!signal.aborted) content.replaceChildren(errorView(e, render));
  }
}
function dimensions() {
  const root = document.documentElement;
  const compact = prefs.compact || innerWidth < 900;
  root.classList.toggle("compact", compact);
  root.style.setProperty("--left", (compact ? 72 : prefs.left) + "px");
  root.style.setProperty("--right", prefs.right + "px");
  root.classList.toggle("drawer", innerWidth - (compact ? 72 : prefs.left) - prefs.right < 472);
}
function handle(side: "left" | "right") {
  const bar = h("div", { class: "resize " + side, title: "Drag to resize" });
  let frame = 0;
  bar.onpointerdown = (e) => {
    bar.setPointerCapture(e.pointerId);
    bar.onpointermove = (ev) => {
      if (side === "left") prefs.left = Math.max(196, Math.min(ev.clientX, 256));
      else prefs.right = Math.max(280, Math.min(innerWidth - ev.clientX, 380));
      if (!frame)
        frame = requestAnimationFrame(() => {
          frame = 0;
          dimensions();
        });
    };
    bar.onlostpointercapture = () => {
      bar.onpointermove = null;
      save();
    };
  };
  return bar;
}
function quick() {
  const field = h("input", { class: "input", placeholder: "Search music or jump to a page", type: "search" });
  const results = h("div", { class: "dialog-list" });
  const { close } = modal(
    "Quick Search",
    h(
      "div",
      { class: "stack" },
      field,
      results,
      h("small", { text: "↑ ↓ Navigate   ·   Enter open   ·   Esc close" }),
    ),
  );
  function update() {
    const q = field.value.trim(),
      match = (name: string) => name.toLowerCase().includes(q.toLowerCase());
    const rows: HTMLElement[] = [];
    function add(label: string, run: () => void) {
      rows.push(
        button(
          label,
          () => {
            close();
            run();
          },
          "dialog-item",
        ),
      );
    }
    if (q) add("Search YouTube Music for “" + q + "”", () => go(searchPath(q)));
    for (const [label, path] of [
      ["Home", "home"],
      ["Library", "library"],
      ["Playlists", "library/playlists"],
      ["Liked Songs", "library/liked"],
      ["Now Playing", "now"],
      ["Queue", "queue"],
      ["Downloads", "library/downloads"],
      ["Explore", "explore"],
      ["Shortcuts", "shortcuts"],
      ["Account", "account"],
      ["Settings", "settings"],
    ])
      if (match(label)) add(label, () => go("/" + path));
    for (const name of prefs.recent) if (match(name)) add(name, () => go(searchPath(name)));
    const queue = state.queue;
    queue.tracks.slice(0, 100).forEach((t, i) => {
      if (rows.length < 18 && match(t.title))
        add("Queue · " + t.title, () => {
          if (queue.version === state.queue.version) attempt(api.queueJump(i));
        });
    });
    results.replaceChildren(...rows);
  }
  update();
  field.oninput = update;
  field.focus();
  results.parentElement!.onkeydown = (e) => {
    const buttons = Array.from(results.querySelectorAll("button"));
    if (e.key === "Enter" && e.target === field) buttons[0]?.click();
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const i = buttons.indexOf(document.activeElement as HTMLButtonElement) + (e.key === "ArrowUp" ? -1 : 1);
      (buttons[i] || field).focus();
    }
  };
}
function find() {
  const input =
    content.querySelector<HTMLInputElement>("input[type=search]") ??
    document.querySelector<HTMLInputElement>(".music-search input");
  if (input) {
    input.focus();
    input.select();
  }
}
function keys(e: KeyboardEvent) {
  if (e.defaultPrevented || e.isComposing || document.querySelector("dialog[open]")) return;
  const t = e.target as HTMLElement;
  const binding =
    (e.ctrlKey ? "Ctrl+" : "") +
    (e.altKey ? "Alt+" : "") +
    (e.shiftKey ? "Shift+" : "") +
    e.key.toLowerCase();
  const typing = t.matches("input,textarea,select");
  if (typing && !e.ctrlKey && !e.altKey) return;
  const assigned = [quick, find, () => go("/settings"), togglePanel][prefs.keys.indexOf(binding)];
  if (assigned) {
    e.preventDefault();
    assigned();
    return;
  }
  if (e.altKey && ["ArrowLeft", "ArrowRight"].includes(e.key)) {
    e.preventDefault();
    history.go(e.key === "ArrowLeft" ? -1 : 1);
    return;
  }
  const selectVisible = content.querySelector<HTMLButtonElement>(".select-visible:not([hidden])");
  if (selectVisible && !typing) {
    if (e.ctrlKey && e.key === "a") {
      e.preventDefault();
      selectVisible.click();
      return;
    }
    if (e.key === "Escape") {
      content.querySelector<HTMLButtonElement>(".select-mode")?.click();
      return;
    }
  }
  if (typing || e.ctrlKey || e.altKey || e.metaKey) return;
  if (e.key === "Escape" && current().name === "now") {
    history.back();
    return;
  }
  if (e.key === "Escape" && document.documentElement.classList.contains("with-queue")) {
    togglePanel();
    return;
  }
  if (e.key === " " && t.closest("button,a")) return;
  const actions: Record<string, () => void> = {
    " ": () => attempt(api.player("toggle")),
    n: () => attempt(api.player("next")),
    p: () => attempt(api.player("previous")),
    ArrowRight: () => attempt(api.seek(state.player.position + 10)),
    ArrowLeft: () => attempt(api.seek(Math.max(0, state.player.position - 10))),
    "/": find,
  };
  const run = actions[e.key];
  if (run) {
    e.preventDefault();
    run();
  }
}
async function main() {
  applyTheme();
  dimensions();
  set("queueOpen", prefs.queue);
  const account = tool(I.user, "Account", () => go("/account"));
  const top = h(
    "header",
    { class: "topbar" },
    tool(I.side, "Toggle sidebar", () => {
      prefs.compact = !prefs.compact;
      dimensions();
      save();
    }),
    tool(I.back, "Back", () => history.back()),
    tool(I.forward, "Forward", () => history.forward()),
    h("span", { class: "grow" }),
    topSearch(),
    h("span", { class: "grow" }),
    tool(I.explore, "Explore", () => go("/explore")),
    account,
    tool(I.settings, "Settings", () => go("/settings")),
  );
  document
    .getElementById("app")!
    .replaceChildren(
      h(
        "div",
        { class: "shell" },
        sidebar(),
        top,
        content,
        queuePanel(),
        playerBar(),
        handle("left"),
        handle("right"),
      ),
    );
  document.addEventListener("keydown", keys);
  let frame = 0;
  window.addEventListener("resize", () => {
    if (!frame)
      frame = requestAnimationFrame(() => {
        frame = 0;
        dimensions();
      });
  });
  window.addEventListener("auris-layout", dimensions);
  let ready = false;
  try {
    await Promise.all([
      events.onPlayerState((p) => set("player", p)),
      events.onQueue((q) => {
        if (state.queue.version !== q.version) set("queue", q);
      }),
      events.onSession((s) => {
        const before = state.session.status;
        set("session", s);
        if (ready && before !== s.status) {
          if (s.status === "signedOut") {
            prefs.recent = [];
            save();
          }
          render();
        }
      }),
    ]);
    const snap = await api.snapshot();
    set("session", snap.session);
    set("player", snap.player);
    set("queue", snap.queue);
  } catch (e) {
    showError(e);
  }
  ready = true;
  window.addEventListener("hashchange", render);
  window.addEventListener("auris-refresh", render);
  render();
}
main();
