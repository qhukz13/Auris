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
`playbin` with audio flags only (no video decode), `souphttpsrc`, `pulsesink` (PipeWire's Pulse
server). Implements `auris_core::player::AudioEngine`: load/play/pause/seek/volume/stop and
position; events: playing, paused, buffering, duration, end-of-stream, error, each tagged with the
load generation so stale events are dropped. Seeks are ACCURATE. The next track's URL is resolved
ahead of time, so a track change costs only stream setup; true gapless (`about-to-finish`) is not
implemented. It knows nothing about YouTube.

### app (Tauri 2 shell)
- Commands and events: the **only** frontend/backend contract, documented in `CODEX_HANDOFF.md` and
  typed in `ui/src/ipc.ts`.
- Login window: a second WebView on Google's real sign-in page. Cookies are read from the WebView's
  cookie store once the flow reaches music.youtube.com, then the window and its data are destroyed.
  The app never sees the password.
- Tray and close-to-tray: closing the main window **destroys** the WebView (freeing ~100 MB) and
  playback continues. The tray icon recreates the window.
- MPRIS (media keys, Xfce panel plugins) through `souvlaki` (zbus, no C deps).
- Single instance.

### ui (TypeScript, no framework)
Plain TypeScript modules plus CSS custom properties, bundled by Vite into static files embedded in
the binary. It renders the generic `Page/Section/Item` model, the queue and the player bar, and all
state comes from backend events. There is no framework runtime. Codex may introduce one (e.g.
Svelte) if it measures the cost.

## Future: Auris Connect (not implemented)

A planned companion app controls desktop playback over the LAN or a private VPN. Nothing of it is
built yet. These are the seams it will use, which exist today:

- **Commands are already UI-independent.** Every operation the desktop UI performs is a call into
  `auris-core`: `PlayerHandle::send(player::Command)` for playback and the queue, `pages::*` for
  home/explore/search/library/browse, and `Api` for likes, library edits and playlists.
  `app/src/commands.rs` only checks input and maps errors; MPRIS and the tray already use the same
  `PlayerHandle`. A Connect server is one more caller of the same functions. When it lands, move the
  input checks from `commands.rs` into a small core facade, so both callers share them.
- **One observable state.** The player actor owns playback and queue state and publishes them on
  `tokio::sync::watch` channels (`PlayerHandle.state`, `PlayerHandle.queue`). Session status comes
  from `Sessions`. These are the payloads of the UI events `player-state`, `queue` and `session`, all
  serde types. A WebSocket hub subscribes to the same receivers and broadcasts the same JSON; `watch`
  coalesces, so a slow client never builds up a backlog. `Queue.version` lets clients detect stale
  views. Index-based queue commands should carry that version once several controllers can edit
  concurrently, so the actor can reject stale edits.
- **Credentials stay on the desktop.** The Google session lives only inside `Api` (redacted `Debug`,
  never serialized to the UI). Remote clients get the same views the UI gets (pages, tracks, player
  state, account name and photo) and never cookies, stream URLs or tracking URLs. Sign-in and sign-out
  stay desktop-only.
- **Pairing and authorization** (to be designed when built): a one-time code or QR shown on the
  desktop, exchanged for a per-device random token stored in the data dir (0600). Each device can be
  listed and revoked. TLS uses a self-signed certificate pinned at pairing. The server listens only
  when Connect is enabled, on LAN/VPN interfaces.
- **Optional, zero cost when off.** A separate crate (`crates/auris-connect`) behind a Cargo feature
  of `app` that is off by default, plus a runtime setting. Disabled builds contain no server code and
  no extra dependencies, and an enabled-but-off setting starts no tasks or sockets. The 200 MB budget
  holds: the hub is a few tasks on the existing tokio runtime.
- **Handoff** (later): the desktop exports `Saved` (queue, index, position), the same structure it
  persists across restarts, and the mobile client resumes from it.

## Security
- Session secrets never cross IPC to the UI and never appear in logs (log redaction tested).
- Tauri capabilities: the main WebView gets only the app's own commands; no shell, fs or http plugins.
- CSP: the UI loads only its own assets plus images from `*.ggpht.com`/`*.googleusercontent.com`/`i.ytimg.com`.
- `.gitignore` excludes session files, cookie dumps, `target/`, `node_modules/`.

## Build dependencies (Void)
`libwebkit2gtk41-devel gstreamer1-devel gst-plugins-base1-devel` (these pull gtk+3-devel and
libsoup3-devel), plus Rust and Node for the UI build. Runtime: the matching non-devel packages, which
are already installed.

## Lyrics

The lazy Now Playing module consumes the existing player-state stream. Rust supplies ordered, timestamped GStreamer samples and provider-neutral lyric intervals. Provider networking and validation live in app/src/lyrics.rs and auris-core pages. The view owns a small session cache, recording preferences and a monotonic projection of the native clock. No lyrics worker is required in the tray. See [timing](LYRICS_DIAGNOSTICS.md), [providers](LYRICS_PROVIDERS.md) and [component selection](LYRICS_RESEARCH.md).

## Downloads and queue history

The main window can request download_track, downloads and remove_download. Rust validates video IDs and derives paths internally. A per-session directory separates saved audio between logins. Downloads use the existing resolver and a confirmed Premium session. The HTTP client streams the resolved audio directly to a private partial file. Successful completion requires the expected byte count, a flush and a session epoch check. Only metadata and completed files are used for listing. The application stores no signed playback URL or reporting data in the download record.

The player-facing StreamSource checks the saved file length and resolves it to a local URI before trying a network stream. Downloads uses play_tracks with a finite queue to avoid radio lookups offline. Queue advancement changes the current index. The UI renders bounded pages of the original order, including played items.
