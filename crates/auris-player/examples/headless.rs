//! Headless playback check: resolve and play a watch target through the real controller
//! and GStreamer engine, printing state once a second. Signed out unless
//! AURIS_DEV_SESSION=1 (uses the stored session). Plays are not reported to YouTube.
//!
//! cargo run -p auris-player --example headless -- <videoId> [seconds] [seek-to]
use std::{sync::Arc, time::Duration};

use auris_core::{
    innertube::Api,
    model::WatchTarget,
    player::{self, Command},
    resolver::Resolver,
    solver::{self, Solver},
    store::{Paths, SessionStore},
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    solver::maybe_run_child();
    tracing_subscriber::fmt().with_env_filter(std::env::var("AURIS_LOG").unwrap_or_else(|_| "info".into())).with_writer(std::io::stderr).init();
    let mut args = std::env::args().skip(1);
    let vid = args.next().ok_or("usage: headless <videoId> [seconds] [seek-to]")?;
    let secs: u64 = args.next().map(|s| s.parse()).transpose()?.unwrap_or(20);
    let seek: Option<f64> = args.next().map(|s| s.parse()).transpose()?;

    let paths = Paths::from_env();
    paths.ensure()?;
    let session = if std::env::var_os("AURIS_DEV_SESSION").is_some() { SessionStore::new(&paths).load().await?.map(|(s, _)| s) } else { None };
    let api = Api::new(&paths, session)?;
    let resolver = Arc::new(Resolver::new(api.clone(), Solver::current_exe()?, &paths));
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let engine = auris_player::GstEngine::new(tx)?;
    let (h, task) = player::spawn(api, resolver, engine, rx, None, Box::new(|_| {}), player::Config { report_plays: false, ..Default::default() });

    let t0 = std::time::Instant::now();
    h.send(Command::PlayWatch(WatchTarget { video_id: Some(vid), playlist_id: None, params: None }));
    let mut first_play = None;
    for i in 0..secs * 4 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let s = h.state.borrow().clone();
        if first_play.is_none() && s.position > 0.0 {
            first_play = Some(t0.elapsed());
            println!("first audio after {:.2}s", t0.elapsed().as_secs_f64());
        }
        if i % 4 == 3 {
            let q = h.queue.borrow().clone();
            println!(
                "t={:>3}s {:?} pos={:.1}/{:?} queue={} track={:?} stream={:?} err={:?}",
                (i + 1) / 4, s.status, s.position, s.duration.map(|d| d.round()), q.tracks.len(),
                s.track.as_ref().map(|t| &t.title), s.stream.as_ref().map(|x| (x.itag, x.bitrate_kbps)), s.error
            );
        }
        if let Some(to) = seek && i == secs * 2 {
            println!("seek -> {to}");
            h.send(Command::Seek(to));
        }
    }
    h.send(Command::Next);
    tokio::time::sleep(Duration::from_secs(5)).await;
    let s = h.state.borrow().clone();
    println!("after next: {:?} {:?} pos={:.1}", s.status, s.track.as_ref().map(|t| &t.title), s.position);
    h.send(Command::Shutdown);
    let _ = task.await;
    Ok(())
}
