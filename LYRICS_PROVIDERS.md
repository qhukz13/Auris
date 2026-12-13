# Sources and coverage

## Policy

Settings → Lyrics controls both defaults and song overrides. Automatic selection reads the recording's local LRC first. The default order then checks LRCLIB (LRC), the regular LRCLIB result from the same request and YouTube Music. Selecting YouTube Music as the default tries it before LRCLIB. Selecting regular LRCLIB prefers the richer result before YouTube Music. Retain the first plain response until all attempts finish. A timed result or explicit instrumental ends the search. Choosing a specific source pins it for that video and suppresses fallback. When both field sets validate, LRCLIB (LRC) retrieves the separate line timeline from the same cached response. The source menu labels previously checked alternatives until expiration. Selecting an untested alternative performs the lookup.

* YouTube Music uses the current next/MPLY route and the existing timed browse client, with browse fallback. A recording-specific endpoint can still carry misaligned cues. These interfaces may change.
* [LRCLIB search](https://lrclib.net/docs) uses only title and first artist. Compare duration and album locally. A separate pooled client has no account cookies or redirects. Requests time out after 5 s with a 4 MiB response limit. A 429 suspends further requests for at least 60 s, using integer Retry-After or 120 s by default. Each provider command has a 10 s deadline and tracks player changes. No prefetch.
* Rust ranks at most 30 candidates and parses up to eight. Require NFKC, case and punctuation normalized title, artist equality or primary credit boundary and duration within 2 s. Check version markers, prefer matching album then CD family, then word flag and duration error. Permit one retry without a recognized parenthesized featured credit only on the same release. No ISRC is available on Track. Same-length alternate mixes, ambiguous artist names and version marker substrings remain risks. No cross-script guessing.
* Validated LyricsFile word spans can replace LRC when timing is ordered and enough lines are present. Invalid word groups lose word emphasis. LRC requires two distinct starts and two nonempty lines. A word label means some real word timings exist, not complete coverage. Syllables and TTML are unsupported. No synthesized timestamps.
* In-memory webview cache holds up to 12 provider/video promises. In-flight requests deduplicate for 15 s, hits expire after 10 minutes, misses after 30 s. Errors evict. Track changes cancel backend work. Revisions and view abort prevent late rendering. Provider results leave with the webview. User files, pins and corrections persist locally.

## Public sample

[100 fixed IDs](ui/tests/public-ids.txt) and [observations](ui/tests/public-coverage.csv) were collected from anonymous public searches, independently of personal history. Up to five song/video results per query, deduplicated. Seeds included Green Day, Beatles, Кино, Земфира, Океан Ельзи, Один в каное, vampstory, Mitski, Bonobo, LiSA anime, remix, slowed, sped up, instrumental piano, Björk and Eminem. Search relevance and geography skew this sample. Genres and edits are search targets, not verified labels.

Counts are exclusive. Syllable count is zero throughout. Latency is mean / nearest-rank p95 in ms.

| Route | Line | Word | Text | Instrumental | Missing | Failures | ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| YouTube Music |51|0|8|0|41|0|992 / 1197|
| Previous LRCLIB proxy |49|0|0|0|50|1|312 / 502|
| New LRCLIB |29|26|4|1|40|0|151 / 293|
| Previous combined proxy |57|0|7|0|36|0|1120 / 1375|
| Auto |56|2|7|1|34|0|1057 / 1227|
| LRCLIB first |32|26|7|1|34|0|570 / 1163|

YouTube first gained seven timed results from LRCLIB. In reverse, YouTube contributed three. The extra combined hit over the previous proxy was HIqQ0PfuPo8, a localized featured credit. 4D7u5KF7SP8 returned YouTube line timing. 1I8czsSYb0A remained plain. VyV54YwPAkk returned both line and word candidates.

Method limits matter. YouTube measures public next via CLI plus timed browse, without authenticated fallback. Previous LRCLIB proxy used public search with title, primary artist, duration and a timestamp pattern. It can differ from the old parser on malformed or unordered files. The final LRCLIB pass used the actual Rust matcher and pooled client. Combined columns model serial short-circuiting by joining provider rows, including requests only when needed. One previous LRCLIB failure was bypassed in the combined route. Network warmth, client and collection time differ. These figures measure candidate availability. Correct and incorrect recording rates are unknown without independently labelled recordings. Do not extrapolate to a personal library or attribute all latency differences to code.

Recompute the table offline with <code>python3 -B bench/lyrics_coverage.py</code>. Recheck the LRCLIB column with <code>cargo test -p auris public_catalog -- --ignored --nocapture</code>. This explicitly queries the public sample with a one-second pause per track and logs IDs, formats, latency and result IDs. Never substitute personal history in a published fixture.

## Service boundary

No additional hosted services were enabled. Better Lyrics / Unison and BiniLyrics need confirmed client permission, attribution, data handling and quotas. Spicy Lyrics has Spotify-specific dependencies. NetEase, QQ Music, KuGou and Kuwo require a verified access and content agreement before adopting third-party adapters. No authorized Musixmatch or Apple Music lyric distribution credentials were supplied. [YouTube captions download](https://developers.google.com/youtube/v3/docs/captions/download) requires permission to edit the video. Do not use page scraping to defeat access restrictions. Public availability of an implementation or endpoint does not authorize redistribution. No lyric bodies are included in fixtures.
