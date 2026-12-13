# Auris

A lightweight YouTube Music desktop client for Linux, built for personal use: Rust core, native
GStreamer playback, and a small web UI in the system WebKitGTK (Tauri 2).

It uses your own Google account through Google's normal sign-in page and keeps Premium, the library,
playlists, history and recommendations. It does not bypass subscriptions or access controls.

- [RESEARCH.md](RESEARCH.md): survey of existing clients and prototype measurements
- [ARCHITECTURE.md](ARCHITECTURE.md): the chosen design and why

Status: working client (Phase 1) and performance pass (Phase 2) done; see `BENCHMARKS.md`. UI redesign handoff: `CODEX_HANDOFF.md`. Future remote control: "Auris Connect" in `ARCHITECTURE.md`.
