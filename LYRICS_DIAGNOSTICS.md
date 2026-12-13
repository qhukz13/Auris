# Timing investigation

These original measurements predate the change to LRCLIB (LRC) as the default. Settings → Lyrics now contains source, view, offset and import controls. A fresh benchmark profile uses the new default, so its cue times can differ from the YouTube baseline.

## Reproduction

Green Day, American Idiot, album American Idiot, **VyV54YwPAkk**, 175 seconds (2:55). The public album recording matches the reported item. Native playback used the release binary, an isolated profile, the project's null audio sink, YouTube Music timedLyricsData and no user adjustment. This reproduces selection and playback of the recording. It cannot establish when vocals reached a listener's ears.

YouTube supplied 36 entries with millisecond start/end ranges, including music markers. First vocal range 12.890–17.800, next 17.800–18.690, music 18.690–23.030. Neither TTML nor a seconds/milliseconds or start/end inversion explained this case.

| Clock for corresponding lines (seconds) | First | Second | Later | Later |
| --- | ---: | ---: | ---: | ---: |
| YouTube Music |12.89|17.80|23.03|28.26|
| LRCLIB 5086785 LyricsFile |12.82|17.81|23.06|28.26|
| LRCLIB 5086785 syncedLyrics |10.41|15.67|20.70|25.95|

Even the same 176 s CD1 result contains two timelines. Identical word timings appeared across multiple releases, including a drumless record, so agreement is weak evidence. This provides a concrete explanation for a possible 2.1–2.5 s mismatch. The user's perceived lag was **not independently reproduced against audible vocals**. For the earlier set choose **LRCLIB (LRC)**. Compare before applying per-result correction. No timestamp has been hardcoded in production.

## Trace and changes

1. YouTube next → MPLY → timed browse, then ordinary browse if needed. The previous fallback accepted the first qualifying artist/title/duration result, including inappropriate releases, and ignored offsets. YouTube timed data short-circuited it on this song. See [provider evidence](LYRICS_PROVIDERS.md).
2. GStreamer playbin position in seconds → engine → player state → Tauri player-state → store. Periodic samples are still about 1 Hz. Previously the webview treated receipt as sample time, even on opening the view partway between ticks. Pause could retain an old position. The new controller also samples on state transitions and dates seeks. Sequence rejects reordered state. Sample age uses same-host wall time at receipt only, ignoring negative or ≥1500 ms age. The first native view snapshot was already 917 ms old.
3. Extrapolate from that anchor using performance.now only while playing, capped at 1.6 seconds without updates. Reconcile on each sample. Pause and buffering freeze extrapolation. Browser throttling or prolonged event gaps can stall focus until a fresh sample. A seek uses the requested position pending confirmation. No IPC polling.
4. Binary search the last start ≤ effective position. The newest onset wins overlaps, equal starts merge, explicit ends are exclusive. Without an end, a line lasts until the next onset. Blank timed rows mark music. Plain reading has no current line. A new track invalidates previous requests.
5. The old renderer advanced cues by 120 ms and faded into emphasis. The new renderer changes current semantics and full contrast immediately. One replaceable timer handles the next line, end or word boundary. Centering is a separate cancellable 100–240 ms cubic ease-out, snapping on very large jumps or reduced motion. Neighbor emphasis touches only two rows either side. Manual scroll suspends centering, not timing. Closing the view clears subscriptions, timeouts and frames.
6. LRC offset +100 moves file times 100 ms earlier. User delay +100 moves activation 100 ms later. Effective clock = playback seconds minus user delay / 1000. Click seeks to normalized start plus delay. Preferences use video ID, provider, result ID when available and onset hash.

## Measurements

Synthetic 1 Hz notifications at playback 17 and 18 s, expected transitions at +800 and +1690 ms. DOM mutation before at +683/+1574 ms (117/116 ms early), final browser run at +807/+1697 ms (7/7 ms late). The logic did not exhibit a fixed half-second late shift.

First optimized native trace, 22 transitions through 90.23 s, including music markers. Positive means late. Excludes view initialization.

| Metric in ms | Median | p95 | Range |
| --- | ---: | ---: | ---: |
| Snapshot age after initial mount (90 samples) |2|3|0–5|
| DOM activation vs local estimate |1.32|1.88|0.02 to 1.90|
| Activation vs next GStreamer position projected back at 1× |0.93|14.85|−8.02 to 19.60|
| Center completion after activation |248|250|245–252|

The first activation metric measures scheduling on the same clock. The second cross-checks a later native sample. Neither measures compositor presentation, acoustic onset, device latency or Bluetooth. Projection is valid for uninterrupted 1× playback. A gap or seek needs separate analysis.

## Repeat

Run <code>cargo test --workspace</code> and from ui run <code>npm run build && node tests/timeline.mjs</code>. Optional <code>node tests/renderer.cjs</code> uses an already installed playwright-core (or PLAYWRIGHT_CORE path) and CHROMIUM executable with mocked IPC. It exercises close cues, pause, seek, stale provider results, offset, independent LRC and static fallback. No browser dependency ships.

Quit any running Auris first. Run <code>python3 -B bench/lyrics.py</code> against the release build. AURIS_TIMING plus AURIS_BENCH_LYRICS opens Now Playing, drains a bounded trace every ten seconds for up to two minutes and reports via stderr. The harness stores that output temporarily and emits aggregates. For manual diagnostics set the webview local storage key <code>auris.lyrics.debug</code> to <code>1</code> and reopen Now Playing. Remove the key and reopen to disable. Console entries include private track metadata, provider, source/result, sample, arrival, age, estimated time, onset, index, activation, settlement and offsets. Keep raw logs private.

A short final debug check during compilation measured three transitions with median 3.79 ms and worst 94.01 ms projected timing error. Debug timing under load is recorded separately from isolated release results.

Release 5e55e4b repeat, 22 transitions. Snapshot age median 2 ms and p95 3 ms. Local activation median 1.19 ms, p95 2.31 ms. Next-sample projection median +0.14 ms, signed p95 +14.21 ms, range −8.49 to +19.21 ms. Centering completed in 249 ms median (244–260 ms). The 100 ms scheduling target held for these observed transitions.
