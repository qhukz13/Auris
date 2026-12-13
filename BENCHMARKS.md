# Benchmarks — Auris

Every number here was measured on the target machine with the scripts in `bench/`. Raw results
are not committed (`bench/results/raw/`). Rerun with the commands below after any change that
could affect performance.

## Environment

| | |
|---|---|
| CPU | Intel Core i5-4210M (2C/4T, 2.6 GHz), governor `schedutil` |
| RAM / disk | 8 GB / SATA SSD |
| GPU | Intel HD 4600, Mesa 26.2.8 |
| OS | Void Linux, kernel 6.18, Xfce (X11), PipeWire 1.6 (Pulse server) |
| Stack | WebKitGTK 4.1 2.50.4, GStreamer 1.28.9, Rust 1.100, Tauri 2.13 |
| Build | `cargo build --release -p auris` (opt-level s, fat LTO, 1 CGU; QuickJS at O3) |

## Method

- **Memory = PSS summed over the app's process tree** (`auris` + `WebKitWebProcess` +
  `WebKitNetworkProcess`, + the short-lived solver child when present), from
  `/proc/<pid>/smaps_rollup` (`bench/memtree.py`). PSS splits shared library pages between the
  processes that map them, so the sum doesn't double count the way RSS does.
- **CPU** = utime+stime of the tree over each sampling interval, as % of one core.
- **Isolation** (`bench/run.py`): each run gets a private D-Bus session (`dbus-run-session`), its own
  `XDG_DATA_HOME`/`XDG_CACHE_HOME` in a temp dir, a copy of the stored session (signed-in runs) and
  of the prepared challenge-solver cache (warm runs), and audio to the null sink `auris_null`.
  Benchmark plays are not reported to YouTube (`AURIS_NO_REPORT`). Windows open without focus.
- **Timings** come from markers the app prints with `AURIS_TIMING=1`. The values below are wall time
  from spawning the process, so they include exec and dynamic loading:
  - `setup`: core, engine and tray ready.
  - `page_loaded`: the UI document has loaded.
  - `ui_ready`: the first view rendered **with data**. For the home feed this includes a network
    round trip to YouTube Music.
  - `first_audio`: the player reports position > 0.
- **Warm start** means the files are in the page cache (another run just happened). **Cold start**
  (`--cold`) evicts the binary and every library it maps with `posix_fadvise(DONTNEED)`. Pages still
  mapped by another running process (any other WebKitGTK app) can't be evicted, so close those first.
- Network-dependent timings (`ui_ready`, `first_audio`) vary with YouTube's response times. Report
  medians of several runs.

```sh
bench/run.py startup --runs 5            # warm start + idle memory (signed in)
bench/run.py startup --runs 5 --cold     # cold start
bench/run.py playback --seconds 120      # window open, playing
bench/run.py tray --seconds 120          # window closed (tray), playing
bench/run.py navigate --seconds 300      # page every 3 s: memory under browsing
bench/run.py tray --seconds 3600 --interval 30   # long-run stability (growth_mb_per_h)
```

## Results

Release build of commit `a17f7ed`, signed in (Premium). Run 2026-12-13.

> **Provisional absolute memory figures.** These runs happened while a separate (debug) Auris was
> open. PSS splits shared library pages among *all* processes that map them, so the figures below
> are somewhat low. Comparisons between them are valid, since every run had the same neighbours. A
> clean rerun with no other WebKitGTK app open will replace them. Rule for future runs: close Auris
> and other WebKitGTK apps, and never run two benchmarks at once.

### Against the targets

| Target | Result | |
|---|---|---|
| ≤ 200 MB while playing | **62 MB** with the window closed (tray); **207 MB** with the window open | met in tray; 7 MB over with the window open (WebKit floor, below) |
| Idle ≤ 100 MB (ideally) | **189 MB** window open; **48 MB** window closed | not reachable with a WebKitGTK window open |
| Cold start < 2 s | window shown at **2.1 s**; UI with home feed at **2.8 s** | see "Startup" |
| Minimal background CPU | idle **0.3 %** (window) / **0.2 %** (tray); playing **4 %** (tray) / **6 %** (window) | decoding Opus is most of it |
| No memory growth | tray: none over 1 h; window open: rerun needed | see "Stability" |
| Distribution < 50 MB | **13.0 MB** single binary (UI embedded) | met |

### Startup (median of runs; wall time from spawn)

| | setup | page loaded | UI ready (home feed rendered) | idle PSS after 5 s |
|---|---|---|---|---|
| Warm (5 runs) | 0.80 s | 1.51 s | **2.25 s** | **189 MB** (auris 80, WebProcess 79, Network 31) |
| Cold* (3 runs) | 1.41 s | 2.12 s | **2.76 s** | 187 MB |

\* Measured while another Auris instance was running, so WebKit's libraries stayed in the page cache
(they couldn't be evicted). A true cold start is slower; rerun with no other WebKitGTK app open.

"UI ready" includes fetching and parsing the home feed from YouTube Music (~0.7 s of network). The
window with the app shell appears at "page loaded".

### Playback

| | first audio | PSS | CPU |
|---|---|---|---|
| Window open | 3.55 s from spawn | **207 MB** (auris 95, WebProcess 83, Network 30) | 6.1 % |
| Window closed (tray) | 3.53 s from spawn | **62 MB** (one process) | 4.1 % |

First audio from launch includes startup, the radio request, the player request, solving the stream
URL's challenges (0.62 s in the solver child, a separate process) and GStreamer pre-roll. When the
player script is new (YouTube ships one every few days), the first play waits for the one-time
solver preparation (~8 s, cached afterwards, normally done in the background at startup).

CPU while playing, per thread (30 s): GStreamer's decode thread (`multiqueue0`, Opus) 2.3 %, Pulse
mainloop 0.6 %, audio queue 0.5 %, network 0.3 %. The open window adds ~1.5 % (WebProcess) for the
once-a-second UI update.

### Browsing (navigate: a different page every 3 s for 5 min, ~100 page loads)

PSS levels off at **~250 MB** (229 → 256 MB; auris 89, WebProcess 135, Network 32). The WebProcess
grows from ~80 to ~135 MB and stays there. WebKit sizes its caches to total RAM and the app can't
lower that limit (see below). Closing the window releases all of it.

### Stability (1 h of continuous playback, radio)

| | PSS over the hour | growth (2nd half) | CPU |
|---|---|---|---|
| Window closed (tray) | 38–45 MB, flat | **+1.6 MB/h** (noise) | 4.1 % |
| Window open | see below | inconclusive | 5.8 % |

Tray: no growth across ~17 track changes.

Window open: about 9 minutes in, all three processes dropped together (−20, −26 and −3 MB). That
was the kernel reclaiming clean library pages under memory pressure from a concurrent release
build, so this run is disturbed. Afterwards the main process stayed flat at ~60 MB for 50 minutes.
WebProcess held 55–57 MB for 40 minutes, then rose to 69.5 MB in the last 10. That could be
reclaimed pages faulting back in or slow growth; it needs a clean, undisturbed rerun before drawing
a conclusion.

## Where the memory goes

With the window open, WebKitGTK costs ~110 MB in its two helper processes (WebProcess ~80 MB,
NetworkProcess ~31 MB) before the app does anything, and its libraries add ~36 MB to the main
process (LLVM 20.6, libwebkit2gtk 9, JavaScriptCore 4, Mesa 3). **~41 MB of this is LLVM**: WebKitGTK 2.50 requires an EGL display, and Mesa's Gallium driver links LLVM, whose
relocated data is private to each process (20.6 MB each in the main process and in WebProcess).
WebKit aborts without EGL, and turning off compositing still loads it. Phase 0 measured a blank
WebKitGTK window at 160 MB and the full music.youtube.com site at ~600 MB.

Closing the window destroys the WebView, so in the tray the app is one process with no GL: 48 MB
idle, 62 MB playing.

## Optimizations (measured, in order)

| Change | Effect |
|---|---|
| Release profile `opt-level="s"`, fat LTO, 1 CGU | binary 21.6 → 12.5 MB; main process −6 MB resident; solver 0.60 → 0.77 s/track |
| …with QuickJS (`rquickjs-sys`) kept at O3 | solver back to 0.62 s; binary 13.0 MB |
| `MALLOC_ARENA_MAX=2` (`mallopt` + env for WebKit children) | −8 MB while playing (tray 80.6 → 72.3) |
| `malloc_trim` after page loads, track changes and window close (coalesced, no timer) | browsing: main process 122 → 89 MB; tray playing 72 → 62 MB |
| Thumbnails requested at displayed size (Google image URLs resize server-side) | fewer decoded pixels per card (226² → 168²); no measurable change in browsing PSS |

Tried and rejected (no gain or worse): WebKit `DocumentViewer` cache model (WebProcess −11 MB but
NetworkProcess +26 MB under browsing), a NetworkProcess memory-pressure limit (no effect), disabling
compositing (LLVM still loaded), and hiding the EGL vendor (WebKit aborts).

## Not done, and why

- **WebProcess memory limit.** WebKit's memory-pressure settings for web processes can only be set
  when the `WebKitWebContext` is constructed, and wry constructs it without exposing that option.
  It would take a patched wry. Expected gain: the ~55 MB browsing growth, not the idle floor.
- **Smaller network buffers.** GStreamer's queues hold ~6.5 MB while playing. Cutting them saves
  ~1 MB and makes playback less tolerant of network drops.
