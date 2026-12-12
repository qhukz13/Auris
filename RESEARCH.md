# Research — Auris (lightweight YouTube Music desktop client)

Date: 2026-12-12. Target: Void Linux, i5-4210M, 8 GB, HD 4600, Xfce/X11.
All numbers below were measured on that machine unless marked "claimed".

## 1. Environment

| Item | State |
|---|---|
| Rust | 1.100 (cargo 1.100) |
| Node / pnpm | 26.8 / 11.8 |
| Python | 3.14 (PyGObject + WebKit2 4.1 + Gst typelibs present) |
| WebKitGTK | libwebkit2gtk41 2.50.4 and webkitgtk-6.0 runtime installed; **no -devel headers** |
| GStreamer | 1.28.9 runtime + base/good/bad/ugly/libav plugins; **no -devel headers** |
| Audio | PipeWire + WirePlumber (pulse compat) |
| Secret Service | only `org.kde.secretservicecompat` is activatable; no gnome-keyring |
| mpv / yt-dlp | not installed (both available in xbps) |
| sudo | requires a password |

## 2. Projects examined

Source was cloned and read, not just READMEs.

| Project | Stack | License | Activity (commits, last 90 days) | Approach |
|---|---|---|---|---|
| [pear-devs/pear-desktop](https://github.com/pear-devs/pear-desktop) (ex th-ch/youtube-music) | Electron 45 + TS, 42 plugins | MIT | 36 | Wraps music.youtube.com and injects plugins |
| [grapedjuice/ytm-rs](https://github.com/grapedjuice/ytm-rs) | Rust, egui/eframe, rodio, wry for login only | GPL-3.0 | 100+ | Fully native: own InnerTube client, EJS in rquickjs, own audio engine |
| [Neo-XD/nocturne-music](https://github.com/Neo-XD/nocturne-music) | Tauri 2 + web UI, Rust InnerTube crate, libmpv, `rustypipe-botguard` (V8) | GPL-3.0 | 100+ | Hybrid; mints PO tokens with a bundled V8 |
| [MUDesigns/ytmd-lite](https://github.com/MUDesigns/ytmd-lite) | Tauri 2 + Svelte + Python Flask (ytmusicapi) + Node bgutil PO-token server | AGPL-3.0 | 39 (1 star) | Hybrid with three runtimes |
| [basiphobe/Basitune](https://github.com/basiphobe/Basitune) | Tauri wrapper around music.youtube.com | custom | 0 | WebView wrapper |
| [sigma67/ytmusicapi](https://github.com/sigma67/ytmusicapi) | Python | MIT | 16 | API library: browse/library/history, no streams |
| Discovered: [nick42d/youtui](https://github.com/nick42d/youtui) → `ytmapi-rs` | Rust | MIT | 11 (crate released 2026-12-11) | Rust port of the ytmusicapi idea: cookie auth, library, history, ratings, playlists, watch playlists; custom queries possible; no home feed parser, no streams |
| Discovered: [yt-dlp/ejs](https://github.com/yt-dlp/ejs) | JS (meriyah + astring bundled) | Unlicense | active | yt-dlp's `n`/`sig` challenge solver, runs in any JS engine incl. QuickJS |
| Discovered: [sozercan/kaset](https://github.com/sozercan/kaset) | Swift, macOS | MIT | active | Native UI + hidden WKWebView for playback (macOS only) |
| Discovered: ThetaDev/rustypipe | Rust | GPL-3.0 | last release 2025-04 | Stale; not considered further |
| Others noted, not applicable: ytmdesktop (Electron), SimpMusic (Android), Musify (Flutter mobile), ytermusic (TUI, stale) |

### Key technical facts found in source

- **Authentication.** Everyone who keeps full account features uses **browser session cookies**
  (`SAPISID` + friends) with a `SAPISIDHASH` Authorization header. ytm-rs and nocturne harvest them
  from an in-app WebKitGTK/WebView2 sign-in window showing Google's real page. ytmusicapi's OAuth
  (TV device flow) now requires the user's own Google Cloud client id/secret, does not work for
  uploads, and TV tokens do not yield WEB_REMIX streams. **Cookie auth through a real sign-in page is
  the only practical route.** No project asks for the password; Google handles it.
- **Premium and streams.** yt-dlp's client policy table marks `web_music` (WEB_REMIX) GVS PO tokens
  `not_required_for_premium=True`; ytm-rs's `webmusic.rs` relies on the same fact. Signed-in Premium
  WEB_REMIX `/player` responses therefore play with only the `sig` and `n` URL challenges solved.
  Non-Premium or anonymous clients need PO tokens (BotGuard) beyond ~1 MiB. That is why nocturne
  bundles V8 and ytmd-lite runs a Node token server.
- **Challenge solving.** yt-dlp moved its solver to `yt-dlp/ejs`: `jsc.default({type:'player', player,
  requests:[{type:'n'|'sig', challenges}], output_preprocessed:true})`. It runs in QuickJS (yt-dlp's
  own QuickJS provider, ytm-rs via rquickjs).
- **History.** The web player reports listening through the `/player` response's
  `playbackTracking.videostatsPlaybackUrl` (and watchtime pings). ytm-rs does this
  (`ytm.rs: report_watchtime`) and ytmapi-rs exposes `AddHistoryItemQuery`. Without it, songs played
  in a third-party client would not appear in history or feed recommendations.
- **Anonymous client churn.** yt-dlp's default anonymous clients have already moved to `tv` and
  `visionos`, and ytm-rs uses `ANDROID_VR`, `visionOS` and `IOS_PRODUCER` for various cases.
  Anonymous paths break often. The signed-in WEB_REMIX path is what the official site uses, so it
  breaks least.

## 3. Prototype measurements (Phase 0)

Scripts: `bench/memtree.py`, `bench/sample.py`, `bench/proto/*`. Metric: **PSS summed over the whole
process tree** (fair to shared libraries), sampled every 15 s. Audio went to a PipeWire null sink.
Song: `4D7u5KF7SP8` (audio track, 6:09). WebKit prototypes use a Python/PyGObject shell. That shell
process (~71–76 MB PSS) is **not** representative of a Rust shell; the WebKit child processes are what
these prototypes measure.

| Prototype | Tree PSS | of which WebKit processes | CPU (one core) |
|---|---|---|---|
| Blank WebKitGTK page (floor) | 160 MB | WebProcess 70.6 + Network 18.4 = 89 MB | ~0 % idle |
| **Approach 1: full music.youtube.com playing** | **603 MB** (peak 621) | WebProcesses 478 + Network 49 = 527 MB | 12–64 % |
| WebKit `<audio>` on a minimal page (verified playing) | 214 MB | WebProcess 106 + Network 32 = 138 MB | 0.1–5 % |
| **Native GStreamer `playbin`, same URL** | **28 MB** | n/a | ~3 % |
| yt-dlp resolving one URL (Python + Node) | **peak 284 MB**, ~5 s, ~100 % CPU | n/a | transient |
| Rust: InnerTube `/player` + EJS in embedded QuickJS, cold (unprocessed player.js) | process RSS ~198 MB (not returned to OS), **12.4 s** | n/a | one-off per player version |
| Same, with cached preprocessed player | **0.87 s** | n/a | per track |

Other timings: music.youtube.com page config 0.2–0.5 s, player.js (2.7 MB) 0.34 s, `/player` 0.2–0.3 s.
Both WEB_REMIX (solved) and ANDROID_VR URLs returned `206` for small ranges and `403` for a 2 MiB
range when anonymous, which is the PO-token cutoff.

### What the numbers say

1. **The WebView wrapper (approach 1) cannot meet the budget.** The official web app alone uses
   about 530 MB in WebKit processes and noticeable CPU while playing, three times the 200 MB target.
   That is before any shell.
2. **WebKitGTK has a floor of about 90 MB** (web + network process) even for a blank page. With a Rust
   shell (~20–30 MB expected), a custom web UI costs about 120–140 MB. The playback target (200 MB) is
   reachable. The idle target (100 MB) is **not reachable while a WebKit window is shown**. It is
   reachable when the window is closed to the tray and the WebView is destroyed, which only works if
   playback is native.
3. **Native GStreamer playback costs ~28 MB**, against ~+50 MB for `<audio>` inside WebKit. It is
   already on the system as a WebKitGTK dependency, so it adds nothing to the download. It handles
   Opus/WebM and AAC/MP4 over HTTP with range seeking, plus gapless playback via `about-to-finish`.
4. **yt-dlp is unusable as the per-track resolver** under the memory and latency budget. The in-process
   EJS + QuickJS solver works and is fast once the preprocessed player is cached. The cold solve's
   memory must be isolated, either in a short-lived helper process or a thread whose arena is
   released. It happens only when YouTube ships a new player (about weekly).

## 4. Signed-in validation

Performed with the owner's Premium account. Session kept in a 0600 tmpfs file and deleted afterwards.

| Check | Result |
|---|---|
| Google sign-in in a WebKitGTK 4.1 window (default UA, `bench/proto/login_proto.py`) | **Works.** The normal flow, including a `gds.google.com` interstitial, landed on music.youtube.com with 11 cookies (`SAPISID`, `__Secure-3PSID`, …) |
| Page config with cookies | `LOGGED_IN: true`, `IS_SUBSCRIBER: true` (usable for Premium detection) |
| Signed-in WEB_REMIX `/player` (SAPISIDHASH auth) | `OK`; audio itags `140, 141, 249, 250, 251, 774`. 141 (AAC 256k) and 774 (Opus ~256k) are Premium-only |
| itag 774 with `sig`/`n` solved in QuickJS, **no PO token** | **Full file downloaded: 12,404,398 / 12,404,398 bytes in 0.64 s** (no 1 MiB cutoff) |
| Library, home feed and history via `/browse` | `FEmusic_liked_videos`, `FEmusic_home`, `FEmusic_history` all returned populated data (history: 200 items) |
| Solver timings when signed in | cold 14.6 s, preprocessed 0.80 s; QuickJS heap 17 MB, process RSS 196 MB after the cold pass (confirms the need to isolate it) |

**Conclusion:** the hybrid architecture is viable on this machine and account. Premium quality,
library, recommendations and history are all available natively without PO tokens or a hidden
browser.

## 5. Limitations (inherent, any architecture except the official web app)

- **Unofficial, undocumented API.** InnerTube request and response shapes, client versions and the
  player challenge algorithm change without notice. Mitigation: isolate in one crate, keep the EJS
  solver as updatable data, keep fallbacks, follow yt-dlp and ytm-rs fixes.
- **Session cookies are full Google-session credentials.** They must be stored like browser
  passwords (Secret Service or a 0600 file) and never logged. Google may rotate or invalidate them
  (password change, "sign out of all devices"). The app must detect that and re-prompt sign-in.
- **No Premium means no clean high-quality path.** Without Premium, WEB_REMIX needs PO tokens (BotGuard).
  This project assumes the user has Premium. A non-Premium fallback (ANDROID_VR/visionOS anonymous
  clients) may work at ~130 kbps but is fragile and out of scope as a guarantee.
- **Features that only exist in the official UI** (ads/promo surfaces, the YouTube "Jam", some
  interactive feed elements, comments) are not reproduced.
- **Terms of service.** Using unofficial clients is against YouTube's ToS. The risk is to the
  account (in practice rare for personal read-only use, but not zero). No subscription or DRM
  mechanism is bypassed: Premium streams are requested as the signed-in Premium user, exactly as the
  web client does.
