import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/components.css";

import { api, events } from "./ipc";
import { h, icon } from "./dom";
import { I } from "./icons";
import { current, go, searchPath } from "./router";
import { set, state } from "./store";
import { buildView, errorView } from "./views";
import { sidebar } from "./components/sidebar";
import { playerBar } from "./components/playerbar";
import { queuePanel } from "./components/queue";
import { showError } from "./toast";

const content = h("div", { class: "content", attrs: { role: "main" } });
const searchInput = h("input", { class: "input search", type: "search", placeholder: "Search songs, albums, artists", attrs: { "aria-label": "Search" } });

let renderId = 0;
let reported = false;
async function render() {
  const id = ++renderId;
  const r = current();
  if (r.name === "search" && document.activeElement !== searchInput) searchInput.value = r.query.get("q") ?? "";
  content.replaceChildren(h("div", { class: "loading", attrs: { "aria-busy": "true" } }));
  try {
    const view = await buildView(r);
    if (id !== renderId) return; // the user navigated away meanwhile
    content.replaceChildren(view);
    content.scrollTop = 0;
    if (!reported) {
      reported = true;
      requestAnimationFrame(() => api.uiReady().catch(() => {}));
    }
  } catch (e) {
    if (id === renderId) content.replaceChildren(errorView(e, render));
  }
}

function layout() {
  const app = document.getElementById("app")!;
  const top = h("div", { class: "topbar" },
    h("button", { class: "icon-btn", title: "Back", onclick: () => history.back() }, icon(I.back)),
    h("form", { class: "search-form", onsubmit: (e: Event) => { e.preventDefault(); const q = searchInput.value.trim(); if (q) go(searchPath(q)); } },
      icon(I.search, "icon muted"), searchInput),
  );
  app.replaceChildren(
    h("div", { class: "shell" },
      sidebar(),
      h("div", { class: "main" }, top, content),
      queuePanel(),
      playerBar(),
    ),
  );
}

function shortcuts() {
  document.addEventListener("keydown", (e) => {
    const t = e.target as HTMLElement;
    if (t.matches("input, textarea, select") || e.ctrlKey || e.altKey || e.metaKey) {
      if (e.ctrlKey && e.key === "f") { e.preventDefault(); searchInput.focus(); }
      return;
    }
    const actions: Record<string, () => void> = {
      " ": () => api.player("toggle"),
      ArrowRight: () => api.seek(state.player.position + 10),
      ArrowLeft: () => api.seek(Math.max(0, state.player.position - 10)),
      n: () => api.player("next"),
      p: () => api.player("previous"),
      q: () => set("queueOpen", !state.queueOpen),
      "/": () => searchInput.focus(),
    };
    const f = actions[e.key];
    if (f) { e.preventDefault(); f(); }
  });
}

async function main() {
  layout();
  shortcuts();
  await Promise.all([
    events.onPlayerState((p) => set("player", p)),
    events.onQueue((q) => set("queue", q)),
    events.onSession((s) => {
      const was = state.session.status;
      set("session", s);
      if (was !== s.status && (s.status === "signedIn" || s.status === "signedOut")) render();
    }),
  ]);
  try {
    const snap = await api.snapshot();
    set("session", snap.session);
    set("player", snap.player);
    set("queue", snap.queue);
  } catch (e) {
    showError(e);
  }
  window.addEventListener("hashchange", render);
  render();
}

main();
