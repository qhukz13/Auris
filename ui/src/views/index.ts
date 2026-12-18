import { api } from "../ipc";
import { h, icon } from "../dom";
import { I } from "../icons";
import { browsePath, go, searchPath, type Route } from "../router";
import { card, filters, renderPage, row, stopLoading } from "../components/page";
import { button, tool, art } from "../components/controls";
import { nowPlaying, queueView } from "../components/queue";
import { shortcuts } from "../components/sidebar";
import { modal } from "../components/dialogs";
import type { CmdError, Item, LibrarySection, Page } from "../types";
import { attempt, showError } from "../toast";
import { prefs, sections, save } from "../preferences";
import { state } from "../store";

const libraries = {
  playlists: "Playlists",
  liked: "Liked Songs",
  songs: "Songs",
  albums: "Albums",
  artists: "Artists",
  history: "History",
  downloads: "Downloads",
};
function personal() {
  return state.session.status === "signedIn";
}
function signIn() {
  return button("Continue with Google", () => attempt(api.signIn()), "btn primary");
}
function account() {
  const { status, account: a } = state.session;
  const title = personal()
    ? a?.name || "Signed in"
    : status === "expired"
      ? "Session expired"
      : status === "signingIn"
        ? "Waiting for Google"
        : "Sign in to Auris";
  return h(
    "div",
    { class: "stack" },
    h("h1", { text: "Account" }),
    h(
      "section",
      { class: "sheet stack account-card" },
      h(
        "div",
        { class: "flex profile" },
        a?.photo && art(a.photo, 64, "avatar"),
        h(
          "div",
          { class: "pair grow" },
          h("h2", { text: title }),
          a?.handle && h("small", { text: a.handle }),
          a?.premium && h("strong", { class: "accent", text: "YouTube Music Premium" }),
        ),
      ),
      personal()
        ? button("Sign out", () => {
            if (confirm("Sign out of YouTube Music? Local shortcuts stay on this device."))
              attempt(api.signOut());
          })
        : status === "signingIn"
          ? h("p", { text: "Finish signing in in the Google window." })
          : h(
              "div",
              { class: "stack" },
              h("p", { text: "Sign in with a Premium account for playback and your personal library." }),
              signIn(),
            ),
    ),
  );
}
function recent() {
  const box = h("div", { class: "stack" });
  const draw = () =>
    box.replaceChildren(
      h(
        "div",
        { class: "between" },
        h("h2", { text: "Recent searches" }),
        button(
          "Clear history",
          () => {
            prefs.recent = [];
            save();
            draw();
          },
          "link",
        ),
      ),
      ...prefs.recent.map((q, i) =>
        h(
          "div",
          { class: "flex" },
          icon(I.history),
          button(q, () => go(searchPath(q)), "plain grow cut"),
          tool(I.remove, "Remove from history", () => {
            prefs.recent.splice(i, 1);
            save();
            draw();
          }),
        ),
      ),
    );
  draw();
  return box;
}
function search(r: Route) {
  const q = r.query.get("q") || "";
  const results = h("div");
  const el = h(
    "div",
    { class: "stack" },
    h("h1", { text: q ? "Results for “" + q + "”" : "Search" }),
    results,
  );
  let revision = 0;
  async function load() {
    const request = ++revision;
    stopLoading();
    if (!q) {
      results.replaceChildren(recent());
      return;
    }
    prefs.recent = [q, ...prefs.recent.filter((x) => x !== q)].slice(0, 12);
    save();
    results.replaceChildren(h("div", { class: "loading", text: "Searching…" }));
    try {
      const p = await api.search(q, r.query.get("p") || undefined);
      if (request !== revision || !el.isConnected) return;
      results.replaceChildren(
        renderPage(p, {
          continuationKind: "search",
          onFilter: (params) => go(searchPath(q, params || undefined)),
        }),
      );
    } catch (e) {
      if (request === revision) results.replaceChildren(errorView(e, load));
    }
  }
  load();
  return el;
}
const items = (p: Page) => p.sections.flatMap((s) => s.items);
async function home(r: Route, signal: AbortSignal) {
  const root = h("div", { class: "home" }),
    filter = h("div");
  const order = prefs.order.filter((i) => !prefs.hidden.includes(i) && (personal() || i === 3));
  if (!personal())
    root.append(
      h(
        "div",
        { class: "sheet stack" },
        h("h2", { text: "Your music on this desktop" }),
        h("p", { text: "Sign in for playlists, listening history and playback." }),
        signIn(),
      ),
    );
  if (!order.length)
    return h(
      "div",
      { class: "stack" },
      root,
      button("Customize Home", () => go("/settings/layout")),
    );

  const sources: LibrarySection[] = ["playlists", "history", "liked"];
  const slots = order.map((i) => {
    const body = h("div", { class: "loading", text: "Loading…" });
    const s = h(
      "section",
      { class: "slot slot-" + i },
      h(
        "div",
        { class: "between" },
        h("h2", { text: i === 3 && !personal() ? "Recommendations" : sections[i] }),
        i !== 3 && h("a", { class: "link", text: "View all", href: "#/library/" + sources[i] }),
      ),
      i === 3 && filter,
      body,
    );
    async function load(): Promise<boolean> {
      try {
        let list: Item[];
        if (i === 3) {
          const page = await api.home(r.query.get("p") || undefined);
          if (page.filters?.length) {
            const chips = filters(page, {
              continuationKind: "browse",
              onFilter: (params) => go("/home" + (params ? "?p=" + encodeURIComponent(params) : "")),
            });
            filter.replaceChildren(
              h(
                "details",
                { open: r.query.has("p") },
                h("summary", { text: "Filter", class: "link" }),
                chips,
              ),
            );
          }
          const first =
            page.sections.find((s) => s.items.some((it) => it.videoId)) ||
            page.sections.find((s) => s.items.length);
          list = first?.items || [];
        } else {
          list = items(await api.library(sources[i])).filter((it) =>
            i === 0 ? it.kind === "playlist" && !["VLLM", "VLSE"].includes(it.browseId || "") : !!it.videoId,
          );
        }
        if (signal.aborted) return false;
        if (i === 0) {
          // Library mixes user and system lists. Preserve provider order within each group.
          const rank = (it: Item) =>
            prefs.pinned.includes(it.browseId || "") ? 0 : it.thumbnails?.length ? 1 : 2;
          list.sort((a, b) => rank(a) - rank(b));
        }
        const mode = prefs.modes[i] === "Auto" ? ["Grid", "Compact", "List", "List"][i] : prefs.modes[i];
        const max = prefs.limits[i] || (mode === "List" ? 10 : 12);
        body.className =
          "items " + (mode === "Grid" ? "items-grid" : mode === "Compact" ? "replays" : "items-list");
        const renderItem = (it: Item) =>
          mode === "Grid" ? card(it) : row(it, undefined, undefined, mode === "Compact" ? "replay" : "lite");
        const visible = list.slice(0, max);
        body.replaceChildren();
        if (!visible.length) body.append(h("small", { text: "Nothing here yet." }));
        else if (!prefs.limits[i] && mode === "Grid") {
          // Avoid decoding clipped covers or creating invisible keyboard stops.
          let start = 0,
            columns = 0;
          const prev = tool(I.back, "Previous items", () => display(start - columns));
          const next = tool(I.forward, "More items", () => display(start + columns));
          const arrows = h("div", { class: "flex shelf-controls" }, prev, next);
          const title = s.querySelector("h2")!;
          title.after(arrows);
          function display(index: number) {
            start = Math.max(0, Math.min(list.length - columns, index));
            arrows.hidden = list.length <= columns;
            prev.disabled = start === 0;
            next.disabled = start + columns >= list.length;
            body.replaceChildren(...list.slice(start, start + columns).map(renderItem));
          }
          const resize = (width: number) => {
            const large = width >= 1024;
            const gap = large ? 24 : 18;
            const count = Math.max(
              1,
              Math.min(
                visible.length,
                Math.round((width + gap) / (prefs.theme.art * (large ? 1.15 : 1) + gap)),
              ),
            );
            if (columns === count) return;
            columns = count;
            body.style.gridTemplateColumns = "repeat(" + count + ",minmax(0,1fr))";
            display(start);
          };
          const width = document.querySelector("main")!.clientWidth;
          resize(width - (width >= 1120 ? 96 : width > 760 ? 64 : 40));
          const observer = new ResizeObserver(([entry]) => {
            if (body.isConnected) resize(entry.contentRect.width);
          });
          observer.observe(body);
          signal.addEventListener("abort", () => observer.disconnect(), { once: true });
        } else {
          if (!prefs.limits[i]) body.classList.add("auto");
          body.append(...visible.map(renderItem));
        }
        return true;
      } catch (e) {
        body.className = "";
        body.replaceChildren(errorView(e, load));
        return false;
      }
    }
    return { s, load };
  });
  root.append(...slots.map((x) => x.s));
  // Prioritize the first personal section over competing requests on a fresh session.
  // Show its actual content first and independently fill the remaining sections.
  const first = await slots[0].load();
  if (signal.aborted) return root;
  const remaining = slots.slice(1).map((slot) => slot.load());
  if (!first) await Promise.all(remaining);
  return root;
}
function createPlaylist() {
  const input = h("input", { class: "input", placeholder: "Playlist title", maxLength: 150, required: true });
  const submit = h("button", { class: "btn primary", text: "Create private playlist" });
  const { close } = modal(
    "Create playlist",
    h(
      "form",
      {
        class: "stack",
        onsubmit: async (e: Event) => {
          e.preventDefault();
          if (!input.value.trim()) return;
          submit.disabled = true;
          try {
            const id = await api.playlistCreate(input.value.trim(), "PRIVATE", []);
            close();
            go(browsePath(id.startsWith("VL") ? id : "VL" + id));
          } catch (e) {
            showError(e);
            submit.disabled = false;
          }
        },
      },
      input,
      submit,
    ),
  );
  input.focus();
}
async function library(section?: string) {
  if (!personal()) return account();
  const key = section as keyof typeof libraries;
  const nav = h(
    "div",
    { class: "flex wrap filters library-tabs" },
    Object.entries(libraries).map(([id, name]) =>
      h("a", { class: "btn" + (id === key ? " selected" : ""), href: "#/library/" + id, text: name }),
    ),
  );
  if (key === "downloads") {
    const tracks = await api.downloads();
    const page: Page = {
      header: { title: "Downloads" },
      sections: [
        {
          layout: "list",
          items: tracks.map((t) => ({ ...t, kind: "song", subtitle: "Saved on this device" })),
        },
      ],
    };
    return h(
      "div",
      { class: "stack" },
      nav,
      tracks.length
        ? renderPage(page, { local: "downloads", continuationKind: "browse" })
        : h(
            "div",
            { class: "sheet stack" },
            icon(I.download),
            h("h1", { text: "Downloads" }),
            h("p", {
              text: "Choose Download for offline listening from a song’s menu. Your saved music will appear here.",
            }),
            button("Find music", () => go("/search"), "btn primary"),
          ),
    );
  }
  if (!Object.hasOwn(libraries, key)) {
    const all = await Promise.allSettled(
      (["playlists", "albums", "artists", "songs"] as LibrarySection[]).map((k) => api.library(k)),
    );
    const page: Page = { sections: [] };
    all.forEach((res, i) => {
      if (res.status === "fulfilled")
        page.sections.push({
          title: ["Playlists", "Saved albums", "Saved artists", "Songs"][i],
          layout: "grid",
          items: items(res.value).slice(0, 8),
        });
    });
    if (!page.sections.length) throw (all[0] as PromiseRejectedResult).reason;
    return h(
      "div",
      { class: "stack" },
      h("h1", { text: "Library" }),
      nav,
      renderPage(page, { continuationKind: "browse", local: "overview" }),
    );
  }
  if (key === "playlists") nav.append(button("Create playlist", createPlaylist, "btn primary"));
  const p = await api.library(key);
  const tracks = ["liked", "history", "songs"].includes(key);
  if (key === "liked") {
    p.header = { title: "Liked Songs", play: p.header?.play };
  }
  if (tracks) p.sections.forEach((s) => (s.layout = "list"));
  p.header ??= { title: libraries[key] };
  return h(
    "div",
    { class: "stack" },
    nav,

    renderPage(p, { local: key, play: p.header.play, continuationKind: "browse" }),
  );
}
export async function buildView(r: Route, signal: AbortSignal): Promise<HTMLElement> {
  switch (r.name) {
    case "home":
      return home(r, signal);
    case "explore":
      return renderPage(await api.explore(), { continuationKind: "browse" });
    case "library":
      return library(r.arg);
    case "search":
      return search(r);
    case "account":
      return account();
    case "queue":
      return queueView();
    case "now":
      return nowPlaying(signal);
    case "settings":
      return (await import("./settings")).settings(r.arg, signal);
    case "shortcuts":
      return h(
        "div",
        { class: "stack" },
        h("h1", { text: "Personal shortcuts" }),
        h("small", { text: "Drag to reorder. Shortcuts stay on this device across sign-ins." }),
        shortcuts(true),
      );
    case "browse": {
      const id = r.arg || "",
        p = await api.browse(id, r.query.get("p") || undefined);
      return renderPage(p, {
        browseId: id,
        local: "detail",
        continuationKind: "browse",
        play: p.header?.play,
        editablePlaylistId: p.header?.editable ? id : undefined,
        onFilter: (params, browseId) => go(browsePath(browseId || id, params || undefined)),
      });
    }
  }
}
export function errorView(e: unknown, retry: () => void) {
  const err = e as Partial<CmdError>;
  return h(
    "div",
    { class: "empty stack" },
    h("p", {
      text:
        err.kind === "sessionExpired"
          ? "Sign in to see this collection."
          : err.kind === "network"
            ? "Can't reach YouTube Music."
            : err.message || "Unable to load this page.",
    }),
    err.kind === "sessionExpired" ? signIn() : button("Retry", retry),
  );
}
