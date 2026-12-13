# Lyrics performance

Void Linux, release profile, same laptop. Baseline f4421d9 was measured before edits. Project bench/run.py used temporary profiles, signed-in playback, no play reports and a null sink. Video VyV54YwPAkk. No concurrent Auris instances. MB is process-tree PSS as reported by the harness. CPU percentages use one core as 100%. Compare medians except where labelled.

| Scenario | Baseline | First optimized build |
| --- | ---: | ---: |
| Warm setup / page / populated Home, 5 runs (ms) |1220 / 2085 / 3046|864 / 1665 / 2311|
| Cold setup / page / populated Home, 3 runs (ms) |2159 / 3384 / 3834|1752 / 2957 / 3401|
| Warm / cold idle PSS |205.2 / 215.8|225.6 / 224.3|
| Main playback, lyrics closed, 120 s, PSS / CPU |233.2 / 5.4%|243.9 / 5.9%|
| First audio in main window (ms) |5201|3989|
| Tray playback, 60 s, PSS / CPU |71.1 / 4.2%|75.8 / 4.6%|
| Tray first audio (ms) |4607|4230|
| Visible lyrics, 90 s, PSS / median CPU |247.4 / 7.8%|242.5 / 9.8%|
| Visible mean CPU / peak PSS |8.80% / 324.9|9.74% / 303.4|
| Visible first → last PSS |247.7 → 247.0|252.2 → 242.3|

The visible comparison is approximate. Baseline opened artwork using a window/PID-checked click and sampled after load. The new build used explicit route activation and numeric tracing. Both sample every two seconds for 90 s. The new trace confirms 22 changes with no queued visual delay. See [measurements](LYRICS_DIAGNOSTICS.md). The visible mean rose 0.94 percentage points across builds. The first optimized build used more memory with lyrics hidden and in the tray. Variance across separate runs, other shared processes, disk page residency and live network behavior limit attribution. The initial benchmark preceded source menu annotations, the independent LRC option, cancellation cache correction and restoration of the original Unicode segmentation lock. The lyrics chunk is lazy (11.08 kB JS, 4.92 kB gzip in the final UI build). No continuous loop in tray or on Home.

## Repeat

With Auris closed and a release build available, run each scenario separately.

~~~sh
python3 -B bench/run.py startup --runs 5
python3 -B bench/run.py startup --cold --runs 3
python3 -B bench/run.py playback --seconds 120 --video VyV54YwPAkk
python3 -B bench/run.py tray --seconds 60 --video VyV54YwPAkk
python3 -B bench/run.py navigate --seconds 300
python3 -B bench/lyrics.py
python3 -B bench/lyrics_coverage.py
~~~

[Provider latency](LYRICS_PROVIDERS.md) was measured separately. No WebKit performance claim is made for alternative renderers. Short traces cannot rule out multi-hour growth, audio hardware latency or regressions on other machines.

## Five-minute navigation

Baseline versus initial optimized build, median 272.75 → 279.05 MB, peak 308.3 → 307.2 MB and median CPU 9.5 → 9.8%. Baseline first/last 242.6/282.0 MB. Optimized first/last 232.8/288.1 MB. The latter's second-half slope was +35.7 MB/h over a short interval, unsuitable for extrapolation. Page initialization and cache growth are included. Some developer tooling and catalog activity overlapped baseline navigation, and short UI builds and tests overlapped part of the second measurement. Neither is an idle leak test.

## Final release check

Compared the saved f4421d9 binary and release 5e55e4b back-to-back, original first for each workload. Same harness and ID, 2 s sampling.

| Scenario | Original | Final |
| --- | ---: | ---: |
| Closed lyrics playback, 45 s, PSS / CPU |241.6 / 5.9%|240.5 / 5.9%|
| First audio in window (ms) |4841|4806|
| Tray, 30 s, PSS / CPU |73.1 / 3.4%|77.3 / 3.4%|
| Tray first audio (ms) |4557|6421|

Closed-view PSS varied between runs. Both tray comparisons show an increase of roughly 4–5 MB. No lyrics webview runs in tray mode. The cause of the PSS difference remains undetermined. Network-dependent first audio varied considerably. No claim of zero regression.

Final 90 s native lyrics run, first audio 3921 ms, PSS median 251.7 MB (251.3–330.0, first 253.4, last 251.9), CPU median 8.3%, mean 9.82%. Versus the original visible test that is +4.3 MB and +1.02 points mean CPU. Versus the final closed view, separate windows differed by 11.2 MB and 2.4 median CPU points. The final trace captured 22 cue changes.
