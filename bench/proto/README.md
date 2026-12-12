# Phase 0 prototypes

Throwaway code that validated the architecture (results in ../../RESEARCH.md).

- `webkit_proto.py blank|ytm ID|audio URL`: WebKitGTK memory under each approach
- `login_proto.py OUT`: Google sign-in in WebKitGTK; writes the Cookie header to OUT (0600)
- `resolve-proto/`: native stream resolution (InnerTube /player + EJS solver in QuickJS).
  `AURIS_COOKIE_FILE=OUT cargo run --release -- VIDEO_ID`. Uses the EJS scripts vendored in
  `crates/auris-core/ejs/`.

Run with `PULSE_SINK=<null sink>` to keep audio off the speakers.
