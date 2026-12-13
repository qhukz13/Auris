# Codex handoff — Auris

Auris is a lightweight YouTube Music desktop client for Linux. Its Rust core handles the Google
session, the YouTube Music API, stream resolution and playback through GStreamer. A small web UI
runs in a Tauri 2 (WebKitGTK) window. **Your job is the UI, everything under `ui/`.** The backend
is finished and tested; treat it as a fixed API.

## Where things are

| | Path | |
|---|---|---|
| **The app (work here)** | `/home/qhukz/Projects/auris` | git repo; the UI is `/home/qhukz/Projects/auris/ui/` |
| The design (read only) | `/home/qhukz/Projects/auris-design/design/` | specs (`DESIGN_HANDOFF.md`, `DESIGN_SYSTEM.md`, `SCREEN_SPECIFICATIONS.md`, `INTERACTION_SPEC.md`, `CUSTOMIZATION_SPEC.md`), `tokens.json`, reference renders in `exports/`, the prototype in `prototype/` (incl. the Inter font files and their license) |

The design is the source of truth for how the app looks and behaves. This document and
`ui/src/ipc.ts` are the source of truth for what the backend can do. Don't edit the design folder,
and don't build or run anything from it: the prototype is reference material, and its demo data,
review affordances and whole-screen redraws stay out of the app (see the design's own
`DESIGN_HANDOFF.md`).

## Status

Phase 1 (functional client) and Phase 2 (performance) are done; see `BENCHMARKS.md`. What works:
- Google sign-in in a private window
- home, explore, search with filters, library (liked music, playlists, songs, albums, artists,
  history), album, artist and playlist pages with infinite scroll
- playback with song radio and automatic continuation
- queue editing, repeat and shuffle
- likes, saving to library, playlist add/remove/create/delete
- plays reported to YouTube history
- MPRIS (media keys, panel applets), tray with close-to-tray
- state restored after a restart (queue, position, volume, repeat; verified)

The current UI is deliberately plain. It's a functional reference, not a design.

## Run and build

```sh
# once: system packages (Void) and UI deps
sudo xbps-install -S libwebkit2gtk41-devel gstreamer1-devel gst-plugins-base1-devel
(cd ui && npm install)

(cd ui && npm run build)            # typecheck + bundle to ui/dist (embedded into the binary)
cargo build -p auris                # debug app (rebuild after every UI build: assets are embedded)
./target/debug/auris                # AURIS_LOG=debug for logs
cargo build --release -p auris      # ~8 min (fat LTO): only for benchmarks and use
cargo test --workspace              # core tests (parser fixtures, queue, player controller)
```

**Single instance.** Only one Auris runs per session: launching a second one just focuses the window
of the one already running. If the user's own Auris is open (it keeps running in the tray after its
window is closed), quit it first with tray → Quit, or ask the user to, before running your build.
The benchmarks avoid this on their own (private D-Bus session), but they also need nothing else
running to give correct numbers.

For quick UI iteration, `cd ui && npx vite` serves the UI in a browser, but `invoke` only works
inside the app. Iterate on layout with the app itself: rebuild the UI, then `cargo build -p auris`
(the debug relink takes seconds).

## Repository

```
crates/auris-core/   session, secret store, InnerTube API, parser, resolver, solver, queue, player
crates/auris-player/ GStreamer engine (implements auris_core::player::AudioEngine)
app/                 Tauri shell: commands.rs (requests), main.rs + session.rs (events), tray, MPRIS
ui/                  the UI: TypeScript, Vite, no framework  ← yours
bench/               benchmark scripts (run.py) and prototypes
```

## The contract: `ui/src/ipc.ts` and `ui/src/types.ts`

The UI talks to the backend **only** through `ui/src/ipc.ts`. `types.ts` mirrors the Rust serde
types (camelCase). Neither may change shape unless the Rust side changes too. Everything else in
`ui/` is free to rewrite.

**Requests** (`api.*` → `app/src/commands.rs`). All are async and reject with
`CmdError { kind, message }`, where `kind` is one of `network | sessionExpired | unplayable |
premiumRequired | protocol | rejected | storage | invalid | other`.

| Group | Calls |
|---|---|
| Session | `snapshot()` → `{session, player, queue}` (call once at startup) · `signIn()` (opens the Google window) · `signOut()` |
| Pages | `home(params?)` · `explore()` · `library(section)` · `browse(browseId, params?)` · `search(query, params?)` · `continuation(token, kind)`: all return `Page` |
| Playback | `play(WatchTarget)` (song + radio, album, playlist, mix) · `playTracks(tracks, start)` · `enqueue(tracks, next)` · `player(toggle/play/pause/stop/next/previous/shuffle/clear)` · `seek(s)` · `setVolume(0..1)` · `setRepeat(off/all/one)` · `queueJump/Remove/Move` |
| Library (signed in) | `rateSong` · `ratePlaylist` · `libraryToggle(token)` · `playlistAdd/Remove/Create/Delete` |
| Bench | `uiReady()`: call once after the first view has rendered with data (startup timing). Keep it. |

**Events** (`events.*`), pushed by the backend:
- `player-state`: `PlayerState` (status, track, index, position, duration, volume, repeat, stream,
  error). Sent on every change, and about once a second while playing.
- `queue`: the whole `Queue` (tracks, current, repeat, version) whenever it changes. Re-render only
  when `version` changes.
- `session`: `SessionInfo` (status `signedOut | signingIn | signedIn | expired`, account name, photo,
  premium).

**The page model** is generic and locale-independent. A `Page` has:
- an optional `header`: title, subtitles, thumbnails, artists, `play`/`radio` targets, `editable`
- `filters`: chips that carry params to re-request with
- `sections`: each with `layout` `list | carousel | grid`, `items`, an optional `continuation`
  token for infinite scroll and an optional `more` link

Each `Item` has a `kind`: `song | video | episode | album | playlist | artist | podcast | link`.
- To open an item: use `browseId` if it has one, otherwise play it.
- To play an item: `{videoId, playlistId}`.

`ui/src/components/page.ts` shows how every case is handled; use it as the reference.

**Routing** is hash-based (`#/home`, `#/explore`, `#/library/<section>`, `#/search?q=&p=`,
`#/browse/<id>?p=`). Keep these routes, or tell the backend side: the navigation benchmark drives
the UI by setting `location.hash` (`app/src/main.rs`, `bench_navigate`).

## What you may change

- Everything under `ui/`: structure, components, CSS, adding a framework (measure it, below), fonts
  (bundle them; the CSP allows only `'self'`), icons, layout, animations, settings UI.
- UI-only settings and themes can live in `localStorage`; it persists in the app's WebView data dir.
- The CSP *image* sources in `app/tauri.conf.json`, if you need another thumbnail host.
- Main-window options (size, minimum size, decorations, title) in `show_main` in `app/src/main.rs`:
  the one place in `app/src/` that's yours.
- One narrow exception in `app/capabilities/main.json`: if the design needs a client-side title bar,
  you may add the window permissions it needs (`core:window:allow-start-dragging`,
  `allow-minimize`, `allow-toggle-maximize`, `allow-close`, `allow-is-maximized`, and
  `allow-set-decorations` or `decorations(false)` in `show_main`). Nothing else in that file.

## When the design needs something the backend doesn't have

The design marks several features as proposed or service-dependent: for example lyrics, quality
selection, close-to-tray and launch-at-login settings, a separate Mini Player window, account
switching, waveform peaks, and search suggestions. Before building any feature, check that
`ipc.ts` has what it needs. If it doesn't:
- don't change `crates/` or `app/src/`, and don't fake it with sample data;
- follow the design's own rule (`DESIGN_HANDOFF.md`, item 4): omit the control or explain its
  absence;
- add an entry to `ui/BACKEND_REQUESTS.md`: the feature, the screen, and the data or command it
  needs. Backend changes are planned for later, from that list.

Anything that needs only the browser side (`localStorage` preferences, themes, layout state, local
recent searches, shortcuts stored locally) is fine. `SessionInfo.account` has a name and photo but no
stable account ID; if something must be stored per account, note it in `BACKEND_REQUESTS.md`.

## What you must not change (ask first)

- `crates/`, `app/src/` (except window options in `show_main`), `app/capabilities/` (except the window permissions above), `app/build.rs`.
- Sign-in, session storage, request signing, stream resolution, the challenge solver, playback and
  history reporting. These are security- and account-sensitive and covered by tests.
- The CSP's `connect-src` (the UI makes no network requests of its own) and the capability list:
  the UI gets no shell, filesystem or HTTP access.
- Never render `CmdError.message` as HTML (use `textContent`); it can contain server text.

## Performance rules

The budget is **≤ 200 MB PSS for the whole process tree while playing**. Today: ~218 MB idle and
~230–243 MB playing with the window open (already over: WebKit's floor), ~70 MB playing in the
tray. WebKit's helper processes alone take ~130 MB, so the UI has almost no headroom, and the UI is the part that can grow. See `BENCHMARKS.md` for the numbers
and the method. Specifically:
- Ship small. The current UI is about 25 KB JS + 9 KB CSS. A framework must justify itself in the
  measurements (Svelte/Solid-sized, not React-sized).
- JavaScript runs **without the JIT** (`JSC_useJIT=0`, set by the app to save memory), so it is
  interpreted: several times slower than in a browser. Keep work in scroll, resize, drag and
  pointer-move handlers small, coalesce it into `requestAnimationFrame`, and update the DOM
  incrementally instead of re-rendering whole views.
- Lazy-load images (`loading="lazy"`), and request thumbnail sizes close to their display size
  (`format.ts` `thumb()`). Images dominate WebProcess memory.
- No timers or animations running while idle or while the window is hidden. Avoid continuous CSS
  animations, blur or backdrop-filter on large areas: the GPU is an HD 4600 and compositing runs on
  the CPU in places.
- Long lists: keep the DOM bounded. Pages already arrive in continuation chunks; don't keep
  thousands of rows rendered.
- Closing the window destroys the WebView (that's how tray mode stays ~70 MB). The UI must rebuild
  everything from `snapshot()` plus events on each open, holding no state that only lives in the page.

**Check after every significant UI change** (release build, ~8 min):

```sh
cargo build --release -p auris
bench/run.py startup --runs 5     # ui_ready and idle PSS: compare with BENCHMARKS.md
bench/run.py playback --seconds 120
bench/run.py navigate --seconds 300
```

A regression is idle PSS up more than ~10 MB, `ui_ready` up more than ~200 ms, or navigation memory
that doesn't level off.

## Git

Work on a branch (e.g. `ui-redesign`) in `/home/qhukz/Projects/auris` and commit in logical steps.
Don't push or open pull requests without the user's approval. No secrets, session files or personal
data in commits; `ui/dist`, `node_modules` and `bench/results/raw` are already ignored.

## Known limitations

- Signed out, the app can browse but not play: playback uses the Premium session, not the anonymous
  path, which needs PO tokens.
- The first play after YouTube ships a new player version waits ~8–10 s while the challenge solver
  is prepared. It's cached afterwards and normally prepared in the background at startup.
- No gapless playback; track changes take a fraction of a second.
- No lyrics, podcasts management, uploads, or settings page yet.
- Secret Service isn't available on this machine, so the session is stored in
  `~/.local/share/auris/session` (0600).
