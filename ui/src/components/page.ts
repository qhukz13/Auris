import { api } from "../ipc";
import { h, icon } from "../dom";
import { I } from "../icons";
import { names, time, toTrack } from "../format";
import { browsePath, go } from "../router";
import { attempt, showError } from "../toast";
import { state } from "../store";
import { prefs, refresh, save } from "../preferences";
import type { ContinuationKind, Header, Item, Page, Section, WatchTarget } from "../types";
import { addToPlaylistDialog } from "./dialogs";
import { button, options, tool, art, select, type Action } from "./controls";
import { editShortcut, fromItem } from "./sidebar";
import { trackActions } from "./queue";

export interface PageContext {
  continuationKind: ContinuationKind;
  play?: WatchTarget;
  editablePlaylistId?: string;
  browseId?: string;
  local?: string;
  selected?: Set<string>;
  onFilter?: (params: string, browseId?: string) => void;
}
const base: PageContext = { continuationKind: "browse" };
const playable = (items: Item[]) => items.map(toTrack).filter((t) => t !== null);
export function open(it: Item) {
  if (it.browseId) go(browsePath(it.browseId, it.params));
  else if (it.videoId || it.playlistId)
    attempt(api.play({ videoId: it.videoId, playlistId: it.playlistId, params: it.params }));
}
function artistLink(name: string, id?: string) {
  return id ? h("a", { href: "#" + browsePath(id), text: name }) : document.createTextNode(name);
}
function actions(it: Item, ctx: PageContext, el: HTMLElement): Action[] {
  const t = toTrack(it),
    signed = state.session.status === "signedIn";
  const list: Action[] = t ? trackActions(t) : [];
  if (it.browseId || it.playlistId || it.videoId)
    list.push(["Add to shortcuts", () => editShortcut(fromItem(it))]);
  if (it.kind === "playlist" && it.browseId) {
    const id = it.browseId;
    list.push([
      prefs.pinned.includes(id) ? "Unpin playlist" : "Pin playlist",
      () => {
        prefs.pinned = prefs.pinned.includes(id)
          ? prefs.pinned.filter((x) => x !== id)
          : [...prefs.pinned, id];
        save();
        refresh();
      },
    ]);
  }
  if (signed && it.videoId)
    list.push([
      it.likeStatus === "like" ? "Remove like" : "Like",
      async () => {
        const next = it.likeStatus === "like" ? "indifferent" : "like";
        try {
          await api.rateSong(it.videoId!, next);
          it.likeStatus = next;
          el.querySelector(".heart")?.classList.toggle("active", next === "like");
        } catch (e) {
          showError(e);
        }
      },
    ]);
  const lib = it.library;
  if (signed && lib)
    list.push([
      lib.inLibrary ? "Remove from library" : "Save to library",
      async () => {
        try {
          await api.libraryToggle(lib.inLibrary ? lib.removeToken : lib.addToken);
          lib.inLibrary = !lib.inLibrary;
        } catch (e) {
          showError(e);
        }
      },
    ]);
  if (signed && ctx.editablePlaylistId && it.videoId && it.setVideoId)
    list.push([
      "Remove from playlist",
      async () => {
        if (!confirm("Remove this track from the playlist?")) return;
        try {
          await api.playlistRemove(ctx.editablePlaylistId!, it.videoId!, it.setVideoId!);
          refresh();
        } catch (e) {
          showError(e);
        }
      },
    ]);
  return list;
}
function activate(el: HTMLElement, run: () => void) {
  el.tabIndex = 0;
  el.onclick = (e) => {
    if (!(e.target as Element).closest("a,button,input")) run();
  };
  el.onkeydown = (e) => {
    if (e.target !== el) return;
    if (e.key === "Enter") run();
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      (
        (e.key === "ArrowUp" ? el.previousElementSibling : el.nextElementSibling) as HTMLElement | null
      )?.focus();
    }
  };
}
export function card(it: Item) {
  const el = h("div", { class: "card" + (it.kind === "artist" ? " round" : ""), title: it.title });
  activate(el, () => open(it));
  const more = options(el, () => actions(it, base, el));
  el.append(
    h(
      "div",
      { class: "card-art" },
      art(it.thumbnails, prefs.theme.art),
      more,
      (it.videoId || it.playlistId) &&
        tool(I.play, "Play", () =>
          attempt(api.play({ videoId: it.videoId, playlistId: it.playlistId, params: it.params })),
        ),
    ),
    h("div", { class: "card-title", text: it.title }),
    h("small", { class: "card-sub", text: it.subtitle || names(it.artists) }),
  );
  return el;
}
export function row(it: Item, ctx: PageContext = base, play = () => open(it), mode = "") {
  const id = it.videoId;
  const el = h("div", {
    class: "row " + mode + (id && state.player.track?.videoId === id ? " playing" : ""),
    dataset: { video: id || "" },
    title: it.title,
  });
  const secondary = it.artists?.length
    ? it.artists.flatMap((a, i) => [i ? ", " : "", artistLink(a.name, a.id)])
    : it.subtitle;
  const choose =
    ctx.selected && id
      ? h("input", { type: "checkbox", title: "Select " + it.title, checked: ctx.selected.has(id) })
      : null;
  if (choose && id)
    choose.onchange = () => {
      if (choose.checked) ctx.selected!.add(id);
      else ctx.selected!.delete(id);
      el.classList.toggle("selected", choose.checked);
      el.dispatchEvent(new Event("selection", { bubbles: true }));
    };
  activate(el, () => (choose ? choose.click() : play()));
  const more = options(el, () => actions(it, ctx, el));
  el.append(
    choose || "",
    art(it.thumbnails, mode === "replay" ? 52 : 40),
    h(
      "div",
      { class: "pair grow" },
      h("strong", null, it.explicit ? "ᴱ " : "", it.title),
      h("small", null, secondary),
    ),
  );
  if (mode === "replay") el.append(icon(I.play));
  else {
    if (!mode && it.album) el.append(h("small", { class: "album" }, artistLink(it.album.name, it.album.id)));
    if (!mode && id && state.session.status === "signedIn") {
      const heart = tool(I.like, "Toggle like", async () => {
        const next = it.likeStatus === "like" ? "indifferent" : "like";
        try {
          await api.rateSong(id, next);
          it.likeStatus = next;
          heart.classList.toggle("active", next === "like");
        } catch (e) {
          showError(e);
        }
      });
      heart.classList.add("heart");
      heart.classList.toggle("active", it.likeStatus === "like");
      el.append(heart);
    }
    el.append(h("small", { text: it.durationSecs ? time(it.durationSecs) : "" }));
    if (!mode) el.append(more);
  }
  return el;
}
function header(hd: Header, page: Page, ctx: PageContext) {
  const items = page.sections.filter((s) => s.layout === "list").flatMap((s) => s.items),
    id = ctx.browseId;
  const tracks = () => playable(items);
  const actions = h("div", { class: "flex wrap" });
  if (hd.play || items.some((i) => i.videoId))
    actions.append(
      button(
        "Play all",
        () => attempt(hd.play ? api.play(hd.play) : api.playTracks(tracks(), 0)),
        "btn primary",
      ),
    );
  if (items.some((i) => i.videoId)) {
    actions.append(
      button("Shuffle loaded", () => {
        const t = tracks();
        for (let i = t.length - 1; i > 0; i--) {
          const j = Math.floor(Math.random() * (i + 1));
          [t[i], t[j]] = [t[j], t[i]];
        }
        attempt(api.playTracks(t, 0));
      }),
      tool(I.queue, "Queue loaded tracks", () => attempt(api.enqueue(tracks(), false), "Added to queue")),
    );
    if (state.session.status === "signedIn")
      actions.append(
        tool(I.add, "Add loaded tracks to playlist", () =>
          addToPlaylistDialog(tracks().map((t) => t.videoId)),
        ),
      );
  }
  if (hd.radio) actions.append(button("Radio", () => attempt(api.play(hd.radio!))));
  if (id)
    actions.append(
      tool(I.pin, "Add to shortcuts", () =>
        editShortcut(
          fromItem({ kind: "link", title: hd.title, browseId: id, thumbnails: hd.thumbnails, subtitle: "" }),
        ),
      ),
    );
  if (ctx.editablePlaylistId)
    actions.append(
      button("Delete playlist", async () => {
        if (!confirm("Permanently delete this playlist?")) return;
        try {
          await api.playlistDelete(ctx.editablePlaylistId!);
          go("/library/playlists");
        } catch (e) {
          showError(e);
        }
      }),
    );
  return h(
    "header",
    { class: "page-header" },
    hd.thumbnails?.length ? art(hd.thumbnails, 172, "page-art") : null,
    h(
      "div",
      { class: "stack" },
      h("h1", { text: hd.title }),
      hd.artists?.length
        ? h(
            "div",
            null,
            hd.artists.flatMap((a, i) => [i ? ", " : "", artistLink(a.name, a.id)]),
          )
        : null,
      hd.subtitle && h("small", { text: hd.subtitle }),
      hd.secondSubtitle && h("small", { text: hd.secondSubtitle }),
      hd.description && h("details", null, h("summary", { text: "About" }), h("p", { text: hd.description })),
      actions,
    ),
  );
}
export function filters(p: Page, ctx: PageContext) {
  return h(
    "div",
    { class: "flex wrap filters" },
    p.filters?.map((f) =>
      button(
        f.label,
        () => ctx.onFilter?.(f.selected ? "" : f.params, f.browseId),
        "btn" + (f.selected ? " selected" : ""),
      ),
    ),
  );
}
// One observer per active route. Unobserve detached sentinels on navigation.
const observer = new IntersectionObserver(
  (entries) => {
    for (const e of entries)
      if (e.isIntersecting && e.target.isConnected) (e.target as HTMLButtonElement).click();
  },
  { rootMargin: "160px" },
);
export function stopLoading() {
  observer.disconnect();
}
function moreButton(token: string, ctx: PageContext, apply: (more: Page) => string | undefined) {
  const b = button(
    "Load more",
    async () => {
      if (b.disabled) return;
      b.disabled = true;
      b.textContent = "Loading…";
      observer.unobserve(b);
      try {
        const page = await api.continuation(token, ctx.continuationKind);
        if (!b.isConnected) return;
        const next = apply(page);
        if (!next || next === token) {
          b.remove();
          return;
        }
        token = next;
        observer.observe(b);
      } catch (e) {
        showError(e);
      }
      b.disabled = false;
      b.textContent = "Load more";
    },
    "btn load-more",
  );
  requestAnimationFrame(() => {
    if (b.isConnected) observer.observe(b);
  });
  return b;
}
export function renderPage(page: Page, ctx: PageContext) {
  const root = h("div", { class: "page" }),
    body = h("div");
  const listMode = !!ctx.local;
  if (page.header) root.append(header(page.header, page, ctx));
  if (page.filters?.length) root.append(filters(page, ctx));
  let sort = "Original order",
    offset = 0;
  const input = h("input", { type: "search", class: "input grow", placeholder: "Find in loaded items" });
  const tools = h(
    "div",
    { class: "flex wrap toolbar" },
    input,
    select(["Original order", "A – Z", "Z – A"], sort, "Sort loaded items", (v) => {
      sort = v;
      offset = 0;
      draw();
    }),
  );
  if (listMode) {
    root.append(tools);
    if (ctx.local !== "liked") {
      tools.append(
        tool(I.grid, "Grid", () => view("grid")),
        tool(I.queue, "List", () => view("list")),
      );
    } else {
      const batch = button("Queue selected", () => {
        const tracks = playable(page.sections.flatMap((s) => s.items)).filter((t) =>
          ctx.selected?.has(t.videoId),
        );
        if (tracks.length) attempt(api.enqueue(tracks, false), "Added to queue");
      });
      batch.hidden = true;
      const toggle = button("Select", () => {
        ctx.selected = ctx.selected ? undefined : new Set();
        toggle.textContent = ctx.selected ? "Done" : "Select";
        batch.hidden = !ctx.selected;
        draw();
      });
      body.addEventListener("selection", () => {
        batch.textContent = "Queue selected (" + ctx.selected?.size + ")";
      });
      tools.append(toggle, batch);
    }
    input.oninput = () => {
      offset = 0;
      draw();
    };
  }
  root.append(body);
  function view(v: string) {
    prefs.views[ctx.local!] = v;
    save();
    draw();
  }
  function draw() {
    body.replaceChildren();
    let count = 0;
    const term = input.value.trim().toLocaleLowerCase();
    for (const s of page.sections) {
      let items = s.items;
      if (term)
        items = items.filter((i) =>
          (i.title + " " + i.subtitle + " " + names(i.artists)).toLocaleLowerCase().includes(term),
        );
      if (sort !== "Original order")
        items = [...items].sort((a, b) => a.title.localeCompare(b.title) * (sort.startsWith("A") ? 1 : -1));
      if (ctx.local === "playlists")
        items = [...items].sort(
          (a, b) =>
            Number(prefs.pinned.includes(b.browseId || "")) - Number(prefs.pinned.includes(a.browseId || "")),
        );
      const start = Math.max(offset - count, 0),
        end = offset + 100 - count;
      count += items.length;
      if (!items.length || start >= items.length || end <= 0) continue;
      const mode = prefs.views[ctx.local || ""] || s.layout;
      const tracks = mode === "list" ? playable(items) : [];
      const visible = items.slice(start, end);
      const head = h(
        "div",
        { class: "between" },
        h("h2", { text: s.title || "" }),
        s.more?.browseId
          ? h("a", {
              class: "link",
              href: "#" + browsePath(s.more.browseId, s.more.params),
              text: "View all",
            })
          : null,
      );
      const group = h(
        "section",
        null,
        (s.title || s.more) && head,
        h(
          "div",
          { class: "items items-" + mode },
          visible.map((it) =>
            mode === "list"
              ? row(it, ctx, () => {
                  if (!it.videoId) return open(it);
                  const playlistId = it.playlistId ?? ctx.play?.playlistId;
                  if (playlistId || ctx.continuationKind === "search")
                    return attempt(api.play({ videoId: it.videoId, playlistId }));
                  attempt(
                    api.playTracks(
                      tracks,
                      Math.max(
                        0,
                        tracks.findIndex((t) => t.videoId === it.videoId),
                      ),
                    ),
                  );
                })
              : card(it),
          ),
        ),
      );
      body.append(group);
    }
    if (!body.childElementCount)
      body.append(
        h("p", { class: "empty", text: term ? "No matches in loaded items." : "Nothing here yet." }),
      );
    function shift(by: number) {
      offset += by;
      draw();
      root.scrollIntoView({ block: "start" });
    }
    if (offset > 0) body.prepend(button("Previous 100", () => shift(-100)));
    if (count > offset + 100) body.append(button("Next 100", () => shift(100)));
    more.hidden = count > offset + 100;
  }
  const more = h("div");
  root.append(more);
  function addSection(s: Section) {
    if (s.continuation)
      more.append(
        moreButton(s.continuation, ctx, (p) => {
          const next = p.sections[0];
          if (!next) return;
          s.items.push(...next.items);
          draw();
          return next.continuation;
        }),
      );
  }
  page.sections.forEach(addSection);
  if (page.continuation)
    more.append(
      moreButton(page.continuation, ctx, (p) => {
        page.sections.push(...p.sections);
        p.sections.forEach(addSection);
        draw();
        return p.continuation;
      }),
    );
  draw();
  return root;
}
