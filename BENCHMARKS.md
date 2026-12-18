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
bench/run.py playback --seconds 3600 --interval 30 --samples   # long-run stability (growth_mb_per_h)
```

## Results

Release build of commit `9562d73` plus the JIT change below, signed in (Premium), run 2026-12-13
with no other Auris or WebKitGTK app running and nothing else heavy on the machine. Earlier
figures (commit `a17f7ed`, measured next to a running debug Auris) were 10–35 MB too low because
that instance shared library pages; they are replaced here.

### Against the targets

| Target | Result | |
|---|---|---|
| ≤ 200 MB while playing | **70 MB** with the window closed (tray); **230–243 MB** with the window open | met in tray; **not met with the window open** (WebKit floor, below) |
| Idle ≤ 100 MB (ideally) | **218 MB** window open | not reachable with a WebKitGTK window open |
| Cold start < 2 s | window shown at **2.6 s**, UI with home feed at **3.5 s** (cold); **1.4 s / 2.3 s** warm | not met cold; window met warm |
| Minimal background CPU | idle **0.3 %** (window) / **0.2 %** (tray); playing **4.2 %** (tray) / **6.0 %** (window) | decoding Opus is most of it |
| No memory growth | **+0.4 MB/h** over 1 h with the window open; +2.7 MB/h tray (120 s run) | met |
| Distribution < 50 MB | **13.0 MB** single binary (UI embedded) | met |

### Startup (median of runs; wall time from spawn)

| | setup | page loaded | UI ready (home feed rendered) | idle PSS after 5 s |
|---|---|---|---|---|
| Warm (5 runs) | 0.72 s | 1.42 s | **2.30 s** | **218 MB** (auris 86, WebProcess 97, Network 35) |
| Cold (3 runs) | 1.59 s | 2.51 s | **3.46 s** | 220 MB |

Cold: the first of the three cold runs was only partly cold (setup 0.84 s); the other two took
1.6 s to setup and 3.5–3.7 s to UI ready. Most of a cold start is reading WebKitGTK, GTK and Mesa
(LLVM alone is 130 MB on disk) from the SSD. "UI ready" includes fetching and parsing the home feed
from YouTube Music (0.7–1.5 s of network, the main source of variance: warm runs ranged 2.1–4.1 s).

### Playback

| | first audio | PSS | CPU |
|---|---|---|---|
| Window open | 4.5 s from spawn | **230 MB** (auris 99, WebProcess 99, Network 32) | 6.0 % |
| Window closed (tray) | 4.5 s from spawn | **70 MB** (one process) | 4.2 % |

First audio from launch includes startup, the radio request, the player request, solving the stream
URL's challenges (0.62 s in the solver child, a separate process) and GStreamer pre-roll; across runs
it was 3.5–4.5 s. When the player script is new (YouTube ships one every few days), the first play
waits for the one-time solver preparation (~8 s, cached afterwards, normally done in the background
at startup).

CPU while playing, per thread (30 s): GStreamer's decode thread (`multiqueue0`, Opus) 2.3 %, Pulse
mainloop 0.6 %, audio queue 0.5 %, network 0.3 %. The open window adds ~1.5 % (WebProcess) for the
once-a-second UI update.

### Browsing (navigate: a different page every 3 s for 5 min, ~100 page loads)

Median **273 MB**, peak 308 MB (auris 103, WebProcess 150, Network 38). The WebProcess grows from
~97 to ~150 MB under this load; WebKit sizes its caches to total RAM and the app can't lower that
limit (see below). Closing the window releases all of it. This is a stress test, far more page loads
than normal use.

### Stability (1 h of continuous playback, radio, window open)

PSS **236–243 MB** for the whole hour, growth **+0.4 MB/h** (second half, least squares), CPU 6.0 %
throughout, over ~17 track changes. No leak. (Tray, earlier run: flat over 1 h.)

## Where the memory goes

With the window open, WebKitGTK costs ~130 MB in its two helper processes (WebProcess ~97 MB,
NetworkProcess ~35 MB) before the app does anything, and its libraries add ~40 MB to the main
process (LLVM 21, libwebkit2gtk 11, JavaScriptCore 4, Mesa 3). Of the WebProcess, ~51 MB is its own
heap (DOM, JavaScript, decoded images), 36 MB libwebkit2gtk, 21 MB LLVM and 14 MB JavaScriptCore. **~41 MB of this is LLVM**: WebKitGTK 2.50 requires an EGL display, and Mesa's Gallium driver links LLVM, whose
relocated data is private to each process (20.6 MB each in the main process and in WebProcess).
WebKit aborts without EGL, and turning off compositing still loads it. Phase 0 measured a blank
WebKitGTK window at 160 MB and the full music.youtube.com site at ~600 MB.

Closing the window destroys the WebView, so in the tray the app is one process with no GL: 70 MB
playing.

The 200 MB target with the window open is therefore out of reach on this stack: WebKit's share
alone is ~170 MB, leaving ~30 MB for the app, its audio pipeline and its UI. Reaching it would take
a different UI toolkit (a native GTK UI, no WebView), which is a project-level change, or a Mesa
build without LLVM (a system-level change).

## Optimizations (measured, in order)

| Change | Effect |
|---|---|
| Release profile `opt-level="s"`, fat LTO, 1 CGU | binary 21.6 → 12.5 MB; main process −6 MB resident; solver 0.60 → 0.77 s/track |
| …with QuickJS (`rquickjs-sys`) kept at O3 | solver back to 0.62 s; binary 13.0 MB |
| `MALLOC_ARENA_MAX=2` (`mallopt` + env for WebKit children) | −8 MB while playing (tray 80.6 → 72.3) |
| `malloc_trim` after page loads, track changes and window close (coalesced, no timer) | browsing: main process 122 → 89 MB; tray playing 72 → 62 MB |
| JavaScriptCore JIT off (`JSC_useJIT=0`, set for WebKit's processes unless already set) | playing −8 to −12 MB (242 → 230), browsing median −13 MB (286 → 273); browsing CPU +1 point; no change in startup times |
| Thumbnails requested at displayed size (Google image URLs resize server-side) | fewer decoded pixels per card (226² → 168²); no measurable change in browsing PSS |

Tried and rejected (no gain or worse): WebKit `DocumentViewer` cache model (WebProcess −11 MB but
NetworkProcess +26 MB under browsing), a NetworkProcess memory-pressure limit (no effect), disabling
compositing (no change; LLVM still loaded), hiding the EGL vendor (WebKit aborts), the DMA-BUF
renderer, with or without shared-memory buffers (+40 MB, WebProcess 99 → 141), Skia CPU rendering
and fewer paint threads (no change), and a smaller JavaScriptCore heap (`JSC_forceRAMSize`, no
change).

## Not done, and why

- **WebProcess memory limit.** WebKit's memory-pressure settings for web processes can only be set
  when the `WebKitWebContext` is constructed, and wry constructs it without exposing that option.
  It would take a patched wry. Expected gain: the ~55 MB browsing growth, not the idle floor.
- **Smaller network buffers.** GStreamer's queues hold ~6.5 MB while playing. Cutting them saves
  ~1 MB and makes playback less tolerant of network drops.

## Auris 0.2.0 desktop release

Void Linux, optimized x86-64 build. Isolated signed-in profiles using bench/run.py, null audio sink, play reports disabled. Five warm starts and three cold starts. Two minutes of main-window playback, followed by five minutes of navigation.

| Metric | Measurement |
| --- | ---: |
| Warm / cold populated Home median | 2594 / 3485 ms |
| Warm / cold idle PSS median | 202.5 / 215.0 MB |
| First audio | 4479 ms |
| Main playback median PSS / CPU | 242.1 MB / 6.5% |
| Navigation median PSS / CPU | 267.8 MB / 10.2% |
| Navigation first / last / peak PSS | 259.9 / 278.7 / 294.5 MB |

Navigation ended above the starting measurement. The second-half slope was +24 MB/h over a short interval. This run cannot establish long-term stability. Playback memory and cold startup remain above target. These measurements cover the online player. Offline playback was separately checked using an isolated temporary download, a fresh process, blocked network requests and a null sink.
