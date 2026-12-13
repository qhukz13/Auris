//! Return freed heap memory to the system after bursts of allocation.
//!
//! Page loads (large JSON documents) and track changes leave freed memory inside glibc's
//! arenas, which it keeps; under browsing that held ~33 MB (BENCHMARKS.md). `malloc_trim`
//! releases it. It's triggered by those events, coalesced, never on a timer, so an idle app
//! does no work.
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static PENDING: AtomicBool = AtomicBool::new(false);

/// Trim shortly after a burst (several calls within the delay coalesce into one trim).
pub fn trim_soon() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        if PENDING.swap(true, Ordering::AcqRel) {
            return;
        }
        tauri::async_runtime::spawn(async {
            tokio::time::sleep(Duration::from_secs(2)).await;
            PENDING.store(false, Ordering::Release);
            // Off the async workers: trimming walks the heap (a few ms).
            let _ = tokio::task::spawn_blocking(|| {
                // SAFETY: malloc_trim has no preconditions.
                unsafe { libc::malloc_trim(0) };
            })
            .await;
        });
    }
}
