# Architecture — Auris

Decision date: 2026-12-12. Evidence: [RESEARCH.md](RESEARCH.md).

## Decision

**Approach 2: a hybrid client.** A Rust core does networking, auth and native GStreamer playback. A
small web UI runs in the system WebKitGTK through **Tauri 2**.

| Approach | Verdict | Reason (measured) |
|---|---|---|
| 1. WebView wrapper of music.youtube.com | Rejected | ~600 MB PSS and 12–64 % CPU while playing; customization only by fragile CSS injection |
| 2. **Hybrid: Rust core + custom web UI** | **Chosen** | Web UI ≈ 120–140 MB (WebKit floor ~90 MB) + GStreamer ~28 MB; full freedom for the Codex redesign; the WebView can be destroyed when hidden while audio continues |
| 3. Fully native UI (egui/GTK) | Not chosen | Lowest RAM (ytm-rs claims ~130 MB on Windows), but egui/GTK make a full visual redesign and theming much harder; the user's plan puts design in a web-skilled agent |
| 4. Fork ytm-rs (or nocturne) | Not chosen | ytm-rs is 115 k lines of GPL egui code with UI and logic interleaved, so a redesign means a rewrite. Nocturne bundles V8 for PO tokens, which a Premium user doesn't need. Both are used as **references** for protocol details |

Electron was not considered beyond Pear's numbers (claimed 638 MB, 397 MB installed).

## Components

```
┌──────────────────────── auris (one binary) ──────────────────────────┐
│  ui/ (TS, served from the binary)   ← Codex owns this                 │
│     │  invoke("cmd", args)  /  listen("event")   (src/ipc.ts only)    │
│  ┌──┴──────────────── app/  (Tauri shell) ─────────────────────────┐  │
│  │ commands.rs  events.rs  tray.rs  mpris.rs  login.rs  lifecycle  │  │
│  └──┬─────────────────────────┬──────────────────────────────────┘  │
│  crates/auris-core (no GUI)   crates/auris-player (GStreamer)        │
│   session  innertube  parse    engine: playbin, gapless, events      │
│   resolver (+ solver child)    no YouTube knowledge                  │
│   queue  history  store                                              │
└──────────────────────────────────────────────────────────────────────┘
  child processes: WebKitWebProcess, WebKitNetworkProcess (only while the window exists),
                   `auris --solve` (only when YouTube ships a new player, a few seconds)
```

### auris-core (pure Rust, no GUI, unit-tested)
- **session**: cookie jar for `.youtube.com`, `SAPISIDHASH` Authorization, account info and Premium
  detection, expiry detection (401/403, `LOGGED_IN:false`), sign-out.
- **store**: secrets in Secret Service (`org.freedesktop.secrets`) when available, else a `0600` file
  in `$XDG_DATA_HOME/auris/`. Non-secret state (queue, volume, settings) in a JSON file.
- **innertube**: one transport for `music.youtube.com/youtubei/v1/*` (browse, search, next, player,
  like, playlist edit, feedback). Retries with backoff on network errors. Client version and
  visitor data come from the site's `ytcfg` and are refreshed when stale.
- **parse**: one lenient parser that turns any browse/search/next response into
  `Page { header, sections: [Section { title, items: [Item] , continuation }] }`.
  `Item` is a song, video, album, playlist, artist or episode, with ids, artists, duration and
  thumbnails. Unknown renderers are skipped, never fatal.
- **resolver**: video id → playable audio URL. Primary path: signed-in WEB_REMIX `/player` + `sig`/`n`
  solved by yt-dlp's EJS solver in embedded QuickJS (vendored, Unlicense). The preprocessed player is
  cached on disk per player version, and the cold preprocessing runs in a short-lived
  `auris --solve` child so its ~200 MB never stays in the main process. URLs are cached until expiry.
  The next track is resolved ahead of time.
- **queue**: ordered tracks, current index, shuffle/repeat, radio continuation via `next`
  (watch playlist) when the queue runs out.
- **history**: playback-tracking pings (`videostatsPlaybackUrl`, watchtime) so plays reach YouTube
  history and recommendations, as the web client sends them.

### auris-player (GStreamer via gstreamer-rs)
`playbin3` with audio only (video sink `fakesink`, no video decode), `souphttpsrc`. Commands:
load/play/pause/seek/volume/stop. Events: state, position (throttled to 1 Hz for the UI),
buffering, end-of-stream, error. Gapless via `about-to-finish`. It knows nothing about YouTube.

### app (Tauri 2 shell)
- Commands and events: the **only** frontend/backend contract, documented in `CODEX_HANDOFF.md` and
  typed in `ui/src/ipc.ts`.
- Login window: a second WebView on Google's real sign-in page. Cookies are read from the WebView's
  cookie store once the flow reaches music.youtube.com, then the window and its data are destroyed.
  The app never sees the password.
- Tray and close-to-tray: closing the main window **destroys** the WebView (freeing ~100 MB) and
  playback continues. The tray icon recreates the window.
- MPRIS (media keys, Xfce panel plugins) through `mpris-server` (zbus, no C deps).
- Single instance.

### ui (TypeScript, no framework)
Plain TypeScript modules plus CSS custom properties, bundled by Vite into static files embedded in
the binary. It renders the generic `Page/Section/Item` model, the queue and the player bar, and all
state comes from backend events. There is no framework runtime. Codex may introduce one (e.g.
Svelte) if it measures the cost.

## Security
- Session secrets never cross IPC to the UI and never appear in logs (log redaction tested).
- Tauri capabilities: the main WebView gets only the app's own commands; no shell, fs or http plugins.
- CSP: the UI loads only its own assets plus images from `*.ggpht.com`/`*.googleusercontent.com`/`i.ytimg.com`.
- `.gitignore` excludes session files, cookie dumps, `target/`, `node_modules/`.

## Build dependencies (Void)
`libwebkit2gtk41-devel gstreamer1-devel gst-plugins-base1-devel` (these pull gtk+3-devel and
libsoup3-devel), plus Rust and Node for the UI build. Runtime: the matching non-devel packages, which
are already installed.
