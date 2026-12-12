# Vendored: yt-dlp EJS challenge solver

`lib.min.js` and `core.min.js` are unmodified copies of yt-dlp-ejs 0.9.0
(<https://github.com/yt-dlp/ejs>, Unlicense). `lib.min.js` bundles meriyah (ISC) and astring (MIT);
their notices are kept at the top of the file.

To update after YouTube changes its player: `pip download yt-dlp-ejs`, copy
`yt_dlp_ejs/yt/solver/{lib,core}.min.js` here, and run `cargo test -p auris-core --test live -- --ignored`.
