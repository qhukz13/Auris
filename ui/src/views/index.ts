// Route → page. Each view fetches a Page and hands it to renderPage with its context.
import { api } from "../ipc";
import { h } from "../dom";
import { browsePath, go, searchPath, type Route } from "../router";
import { renderPage } from "../components/page";
import type { CmdError, LibrarySection } from "../types";
import { attempt } from "../toast";

const SECTIONS: LibrarySection[] = ["playlists", "songs", "albums", "artists", "liked", "history"];

export async function buildView(r: Route): Promise<HTMLElement> {
  switch (r.name) {
    case "home": {
      const p = r.query.get("p") ?? undefined;
      const page = await api.home(p);
      return renderPage(page, { continuationKind: "browse", onFilter: (params) => go("/home" + (params ? "?p=" + encodeURIComponent(params) : "")) });
    }
    case "explore":
      return renderPage(await api.explore(), { continuationKind: "browse" });
    case "library": {
      const section = SECTIONS.includes(r.arg as LibrarySection) ? (r.arg as LibrarySection) : "playlists";
      const page = await api.library(section);
      page.header ??= { title: section[0].toUpperCase() + section.slice(1) };
      return renderPage(page, { continuationKind: "browse", play: page.header.play, editablePlaylistId: page.header.editable ? "VLLM" : undefined });
    }
    case "search": {
      const q = r.query.get("q") ?? "";
      if (!q) return h("p", { class: "empty", text: "Type to search." });
      const page = await api.search(q, r.query.get("p") ?? undefined);
      return renderPage(page, { continuationKind: "search", onFilter: (params) => go(searchPath(q, params || undefined)) });
    }
    case "browse": {
      const id = r.arg ?? "";
      const page = await api.browse(id, r.query.get("p") ?? undefined);
      return renderPage(page, {
        continuationKind: "browse",
        play: page.header?.play,
        editablePlaylistId: page.header?.editable ? id : undefined,
        onFilter: (params, browseId) => go(browsePath(browseId ?? id, params || undefined)),
      });
    }
  }
}

export function errorView(e: unknown, retry: () => void): HTMLElement {
  const err = e as Partial<CmdError>;
  if (err?.kind === "sessionExpired") {
    return h("div", { class: "empty" },
      h("p", { text: "Sign in to YouTube Music to see this." }),
      h("button", { class: "btn primary", text: "Sign in", onclick: () => attempt(api.signIn()) }));
  }
  const msg = err?.kind === "network" ? "Can't reach YouTube Music. Check your connection." : err?.message ?? String(e);
  return h("div", { class: "empty" }, h("p", { text: msg }), h("button", { class: "btn", text: "Retry", onclick: retry }));
}
