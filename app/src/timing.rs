//! Startup/playback timing markers for the benchmark scripts (bench/). Off unless
//! AURIS_TIMING is set; then each first occurrence prints `AURIS_TIMING <event> <ms>`
//! on stdout, measured from the start of `main`.
use std::collections::HashSet;
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static START: OnceLock<Instant> = OnceLock::new();
static SEEN: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);

pub fn init() {
    START.get_or_init(Instant::now);
}

pub fn enabled() -> bool {
    std::env::var_os("AURIS_TIMING").is_some()
}

pub fn mark(event: &'static str) {
    if !enabled() {
        return;
    }
    let Some(start) = START.get() else { return };
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.get_or_insert_with(HashSet::new).insert(event) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "AURIS_TIMING {event} {}", start.elapsed().as_millis());
        let _ = out.flush();
    }
}
