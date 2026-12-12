// Renders any Page (home, search, library, album, artist, playlist) the same way.
import { api } from "../ipc";
import { h, icon } from "../dom";
import { I } from "../icons";
import { names, thumb, time, toTrack } from "../format";
import { browsePath, go } from "../router";
import { attempt, showError } from "../toast";
import { state } from "../store";
import type { ContinuationKind, Header, Item, Page, Section, WatchTarget } from "../types";
import { addToPlaylistDialog } from "./dialogs";

export interface PageContext {
  /** How to fetch more of this page's sections. */
  continuationKind: ContinuationKind;
  /** Play target of the page (album/playlist), so a song plays in its context. */
  play?: WatchTarget;
  /** Editable playlist id, to offer removal. */
  editablePlaylistId?: string;
  onFilter?: (params: string, browseId?: string) => void;
}

export function renderPage(page: Page, ctx: PageContext): HTMLElement {
  const root = h("div", { class: "page" });
  if (page.header) root.appendChild(header(page.header, page));
  if (page.filters?.length) {
    root.appendChild(
      h("div", { class: "chips" }, page.filters.map((f) =>
        h("button", { class: "chip" + (f.selected ? " selected" : ""), text: f.label, onclick: () => ctx.onFilter?.(f.selected ? "" : f.params, f.browseId) }),
      )),
    );
  }
  for (const s of page.sections) root.appendChild(section(s, ctx));
  if (page.continuation) root.appendChild(loadMore(page.continuation, ctx, (more) => {
    for (const s of more.sections) root.insertBefore(section(s, ctx), root.lastChild);
    return more.continuation;
  }));
  if (!page.sections.length && !page.header) root.appendChild(h("p", { class: "empty", text: "Nothing here." }));
  return root;
}

function header(hd: Header, page: Page): HTMLElement {
  const img = thumb(hd.thumbnails, 220);
  const tracks = page.sections.filter((s) => s.layout === "list").flatMap((s) => s.items).map(toTrack).filter((t) => t !== null);
  return h("header", { class: "page-header" },
    img && h("img", { class: "page-art", src: img, alt: "", loading: "lazy" }),
    h("div", { class: "page-meta" },
      h("h1", { text: hd.title }),
      hd.artists?.length ? h("div", { class: "page-artists" }, hd.artists.map((a) => artistLink(a.name, a.id))) : null,
      hd.subtitle && h("div", { class: "muted", text: hd.subtitle }),
      hd.secondSubtitle && h("div", { class: "muted", text: hd.secondSubtitle }),
      hd.description && h("p", { class: "page-description", text: hd.description }),
      h("div", { class: "page-actions" },
        hd.play ? h("button", { class: "btn primary", onclick: () => attempt(api.play(hd.play!)) }, icon(I.play), "Play") :
          tracks.length ? h("button", { class: "btn primary", onclick: () => attempt(api.playTracks(tracks, 0)) }, icon(I.play), "Play") : null,
        hd.radio && h("button", { class: "btn", onclick: () => attempt(api.play(hd.radio!)) }, icon(I.radio), "Radio"),
        tracks.length ? h("button", { class: "btn", title: "Add all to queue", onclick: () => attempt(api.enqueue(tracks, false), "Added to queue") }, icon(I.queue), "Queue") : null,
      ),
    ),
  );
}

function section(s: Section, ctx: PageContext): HTMLElement {
  const el = h("section", { class: `section section-${s.layout}` });
  if (s.title || s.more) {
    el.appendChild(h("div", { class: "section-head" },
      h("h2", { text: s.title ?? "" }),
      s.more?.browseId ? h("a", { class: "more", href: "#" + browsePath(s.more.browseId, s.more.params), text: "More" }) : null,
    ));
  }
  const body = h("div", { class: `items items-${s.layout}` });
  const tracks = s.items.map(toTrack);
  s.items.forEach((it) => body.appendChild(s.layout === "list" ? row(it, () => playFromList(it, tracks, ctx), ctx) : card(it)));
  el.appendChild(body);
  if (s.continuation) el.appendChild(loadMore(s.continuation, ctx, (more) => {
    const next = more.sections[0];
    if (!next) return undefined;
    const moreTracks = next.items.map(toTrack);
    next.items.forEach((it) => body.appendChild(s.layout === "list" ? row(it, () => playFromList(it, moreTracks, ctx), ctx) : card(it)));
    return next.continuation;
  }));
  return el;
}

/** A song in a list: play it within the page's context (album/playlist) when there is one. */
function playFromList(it: Item, tracks: (ReturnType<typeof toTrack>)[], ctx: PageContext) {
  if (!it.videoId) return open(it);
  const playlistId = it.playlistId ?? ctx.play?.playlistId;
  if (playlistId) return attempt(api.play({ videoId: it.videoId, playlistId }));
  if (ctx.continuationKind === "search") return attempt(api.play({ videoId: it.videoId })); // song radio
  const list = tracks.filter((t) => t !== null);
  const start = list.findIndex((t) => t.videoId === it.videoId);
  return attempt(api.playTracks(list, Math.max(0, start)));
}

export function open(it: Item) {
  if (it.browseId) go(browsePath(it.browseId, it.params));
  else if (it.videoId) attempt(api.play({ videoId: it.videoId, playlistId: it.playlistId }));
  else if (it.playlistId) attempt(api.play({ playlistId: it.playlistId }));
}

function artistLink(name: string, id?: string): Node {
  return id ? h("a", { href: "#" + browsePath(id), text: name, onclick: (e: Event) => e.stopPropagation() }) : document.createTextNode(name);
}

function row(it: Item, onPlay: () => void, ctx: PageContext): HTMLElement {
  const img = thumb(it.thumbnails, 48);
  const playing = !!it.videoId && state.player.track?.videoId === it.videoId;
  const secondary = it.artists?.length
    ? h("span", null, ...it.artists.flatMap((a, i) => [i ? ", " : "", artistLink(a.name, a.id)]), it.album ? " · " : "", it.album ? artistLink(it.album.name, it.album.id) : "")
    : h("span", { text: it.subtitle });
  return h("div", {
    class: "row" + (playing ? " playing" : ""),
    dataset: { videoId: it.videoId ?? "" },
    ondblclick: onPlay,
    onkeydown: (e: KeyboardEvent) => e.key === "Enter" && onPlay(),
    tabIndex: 0,
  },
    h("button", { class: "row-art", title: it.videoId ? "Play" : "Open", onclick: onPlay },
      img ? h("img", { src: img, alt: "", loading: "lazy", decoding: "async" }) : h("span", { class: "art-placeholder" }),
      h("span", { class: "row-art-play" }, icon(I.play)),
    ),
    h("div", { class: "row-text", onclick: () => !it.videoId && open(it) },
      h("div", { class: "row-title" }, it.explicit ? h("span", { class: "explicit", text: "E", title: "Explicit" }) : null, it.title),
      h("div", { class: "row-sub muted" }, secondary),
    ),
    h("div", { class: "row-actions" }, itemActions(it, ctx)),
    h("div", { class: "row-time muted", text: it.durationSecs ? time(it.durationSecs) : "" }),
  );
}

function card(it: Item): HTMLElement {
  const img = thumb(it.thumbnails, 180);
  const round = it.kind === "artist";
  const playable = it.videoId || it.playlistId;
  return h("div", { class: "card" + (round ? " round" : ""), tabIndex: 0, onkeydown: (e: KeyboardEvent) => e.key === "Enter" && open(it) },
    h("div", { class: "card-art", onclick: () => open(it) },
      img ? h("img", { src: img, alt: "", loading: "lazy", decoding: "async" }) : h("span", { class: "art-placeholder" }),
      playable ? h("button", {
        class: "card-play", title: "Play",
        onclick: (e: Event) => { e.stopPropagation(); attempt(api.play({ videoId: it.videoId, playlistId: it.playlistId })); },
      }, icon(I.play)) : null,
    ),
    h("div", { class: "card-title", text: it.title, onclick: () => open(it) }),
    h("div", { class: "card-sub muted", text: it.subtitle || names(it.artists) }),
  );
}

/** Per-item buttons: play next, add to queue, like, library, playlist edits. */
function itemActions(it: Item, ctx: PageContext): HTMLElement[] {
  const out: HTMLElement[] = [];
  const t = toTrack(it);
  const signedIn = state.session.status === "signedIn";
  if (t) {
    out.push(h("button", { class: "icon-btn", title: "Play next", onclick: () => attempt(api.enqueue([t], true), "Playing next") }, icon(I.playNext)));
    out.push(h("button", { class: "icon-btn", title: "Add to queue", onclick: () => attempt(api.enqueue([t], false), "Added to queue") }, icon(I.queue)));
  }
  if (signedIn && it.videoId) {
    const liked = it.likeStatus === "like";
    const btn = h("button", { class: "icon-btn" + (liked ? " active" : ""), title: liked ? "Remove like" : "Like" }, icon(I.like));
    btn.onclick = async () => {
      const next = it.likeStatus === "like" ? "indifferent" : "like";
      try {
        await api.rateSong(it.videoId!, next);
        it.likeStatus = next;
        btn.classList.toggle("active", next === "like");
      } catch (e) { showError(e); }
    };
    out.push(btn);
    out.push(h("button", { class: "icon-btn", title: "Add to playlist", onclick: () => addToPlaylistDialog([it.videoId!]) }, icon(I.add)));
  }
  if (signedIn && it.library) {
    const lib = it.library;
    const btn = h("button", { class: "icon-btn" + (lib.inLibrary ? " active" : ""), title: lib.inLibrary ? "Remove from library" : "Save to library" }, icon(lib.inLibrary ? I.librarySaved : I.libraryAdd));
    btn.onclick = async () => {
      try {
        await api.libraryToggle(lib.inLibrary ? lib.removeToken : lib.addToken);
        lib.inLibrary = !lib.inLibrary;
        btn.replaceChildren(icon(lib.inLibrary ? I.librarySaved : I.libraryAdd));
        btn.classList.toggle("active", lib.inLibrary);
      } catch (e) { showError(e); }
    };
    out.push(btn);
  }
  if (signedIn && ctx.editablePlaylistId && it.videoId && it.setVideoId) {
    out.push(h("button", {
      class: "icon-btn", title: "Remove from playlist",
      onclick: async (e: Event) => {
        const rowEl = (e.currentTarget as HTMLElement).closest(".row");
        if (await attempt(api.playlistRemove(ctx.editablePlaylistId!, it.videoId!, it.setVideoId!), "Removed") !== undefined) rowEl?.remove();
      },
    }, icon(I.remove)));
  }
  return out;
}

/** "Load more" that also triggers itself when scrolled into view. */
function loadMore(token: string, ctx: PageContext, apply: (p: Page) => string | undefined): HTMLElement {
  let next: string | undefined = token;
  let busy = false;
  const btn = h("button", { class: "btn load-more", text: "Load more" });
  const run = async () => {
    if (busy || !next) return;
    busy = true;
    btn.textContent = "Loading…";
    try {
      next = apply(await api.continuation(next, ctx.continuationKind));
    } catch (e) {
      showError(e);
    }
    busy = false;
    btn.textContent = "Load more";
    if (!next) { obs.disconnect(); btn.remove(); }
  };
  const obs = new IntersectionObserver((es) => es.some((e) => e.isIntersecting) && run(), { rootMargin: "400px" });
  btn.onclick = run;
  queueMicrotask(() => obs.observe(btn));
  return btn;
}
