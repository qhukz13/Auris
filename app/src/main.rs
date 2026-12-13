//! Auris desktop shell: wires the core (session, API, player) to the WebView UI, the
//! tray and MPRIS. UI ↔ backend contract: `commands.rs` (requests) and the events
//! emitted here (`player-state`, `queue`, `session`). See CODEX_HANDOFF.md.

mod commands;
mod lyrics;
mod media;
mod memory;
mod session;
mod timing;
mod tray;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use auris_core::innertube::Api;
use auris_core::player::{self, PlayerHandle, Saved};
use auris_core::resolver::Resolver;
use auris_core::solver::{self, Solver};
use auris_core::store::{Paths, SessionStore, load_json, save_json};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};

pub const MAIN: &str = "main";

pub struct AppState {
    pub api: Api,
    pub player: PlayerHandle,
    pub resolver: Arc<Resolver>,
    pub sessions: session::Sessions,
    pub quitting: AtomicBool,
}

fn main() {
    // Must come first: this binary doubles as the challenge-solver child process.
    solver::maybe_run_child();
    timing::init();

    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_env("AURIS_LOG").unwrap_or_else(|_| "warn,auris=info,auris_core=info".into()))
        .with_writer(std::io::stderr)
        .init();

    // WebKitGTK's DMA-BUF renderer draws nothing on some GPU drivers; the user can
    // still opt back in by setting the variable themselves.
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // SAFETY: single-threaded at this point (before any runtime or GTK starts).
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }
    // The UI's script is small, so the interpreter keeps up; without the JIT the web
    // process uses ~8 MB less (BENCHMARKS.md). Inherited by WebKit's child processes.
    if std::env::var_os("JSC_useJIT").is_none() {
        // SAFETY: as above.
        unsafe { std::env::set_var("JSC_useJIT", "0") };
    }

    limit_malloc_arenas();

    let hidden = std::env::args().any(|a| a == "--hidden");
    // Benchmark hook (bench/): start playing this video once set up. Plays started this
    // way, or with AURIS_NO_REPORT set, are not reported to YouTube.
    let bench_play = std::env::var("AURIS_BENCH_PLAY").ok().filter(|v| !v.is_empty());
    let report_plays = bench_play.is_none() && std::env::var_os("AURIS_NO_REPORT").is_none();
    let paths = Paths::from_env();
    if let Err(e) = paths.ensure() {
        eprintln!("auris: cannot create data directories: {e}");
        std::process::exit(1);
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| show_main(app)))
        .invoke_handler(commands::handler())
        .setup(move |app| {
            let handle = app.handle().clone();
            let store = Arc::new(SessionStore::new(&paths));
            // Load the stored session before anything talks to YouTube.
            let stored = tauri::async_runtime::block_on(store.load()).unwrap_or_else(|e| {
                tracing::warn!("could not read stored session: {e}");
                None
            });
            let backend = stored.as_ref().map(|(_, b)| *b);
            let api = Api::new(&paths, stored.map(|(s, _)| s))?;
            let resolver = Arc::new(Resolver::new(api.clone(), Solver::current_exe()?, &paths));

            let (ev_tx, ev_rx) = tokio::sync::mpsc::unbounded_channel();
            let engine = auris_player::GstEngine::new(ev_tx).map_err(|e| format!("audio engine: {e}"))?;
            let state_file = paths.data.join("state.json");
            let saved: Option<Saved> = load_json(&state_file);
            let save = Box::new(move |s: &Saved| {
                if let Err(e) = save_json(&state_file, s) {
                    tracing::warn!("could not save player state: {e}");
                }
            });
            let (player, _task) = tauri::async_runtime::block_on(async {
                player::spawn(
                    api.clone(),
                    resolver.clone(),
                    engine,
                    ev_rx,
                    saved,
                    save,
                    player::Config {
                        report_plays,
                        ..Default::default()
                    },
                )
            });

            let sessions = session::Sessions::new(handle.clone(), api.clone(), store, backend);
            app.manage(AppState {
                api: api.clone(),
                player: player.clone(),
                resolver: resolver.clone(),
                sessions,
                quitting: AtomicBool::new(false),
            });

            forward_events(&handle, &player);
            session::start(&handle);
            tray::create(&handle)?;
            media::start(&handle, player.clone());

            // Prepare the challenge solver in the background, so the first play of a
            // new YouTube player version doesn't wait ~10 s.
            let r = resolver.clone();
            tauri::async_runtime::spawn(async move {
                if api.is_signed_in()
                    && let Err(e) = r.warm_up().await
                {
                    tracing::info!("solver warm-up skipped: {e}");
                }
            });

            if let Some(v) = bench_play.clone() {
                player.send(player::Command::PlayWatch(auris_core::model::WatchTarget {
                    video_id: Some(v),
                    playlist_id: None,
                    params: None,
                }));
            }
            if !hidden {
                show_main(&handle);
            }
            if let Some(secs) = std::env::var("AURIS_BENCH_NAV").ok().and_then(|v| v.parse::<f64>().ok()) {
                bench_navigate(&handle, secs);
            }
            if timing::enabled() && std::env::var_os("AURIS_BENCH_LYRICS").is_some() && !hidden {
                let app = handle.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
                    if let Some(window) = app.get_webview_window(MAIN) {
                        let _ = window.eval("window.aurisCueTrace=[];location.hash='/now'");
                        for _ in 0..12 {
                            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                            let _ = window.eval_with_callback("JSON.stringify(window.aurisCueTrace?.splice(0))", |json| eprintln!("CUES {json}"));
                        }
                    }
                });
            }
            timing::mark("setup");
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build the application")
        .run(|app, event| match event {
            // Closing the window keeps playing in the tray; only "Quit" exits.
            RunEvent::ExitRequested { api, code, .. } => {
                let quitting = app.state::<AppState>().quitting.load(Ordering::SeqCst);
                if code.is_none() && !quitting {
                    api.prevent_exit();
                }
            }
            // Closing the window frees the WebView; hand the memory back.
            RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::Destroyed,
                ..
            } if label == MAIN => memory::trim_soon(),
            RunEvent::Exit => {
                let st = app.state::<AppState>();
                st.player.send(player::Command::Shutdown);
                // Give the player task a moment to persist state.
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            _ => {}
        });
}

/// Show the main window, creating it if it was closed. Closing destroys it, which
/// frees the WebView's memory while playback continues.
pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let built = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("Auris")
        .inner_size(1100.0, 720.0)
        .min_inner_size(420.0, 360.0)
        // Benchmark runs (AURIS_TIMING) must not steal focus from whatever you are doing.
        .focused(!timing::enabled())
        .on_page_load(|_, p| {
            if p.event() == tauri::webview::PageLoadEvent::Finished {
                timing::mark("page_loaded");
            }
        })
        .build();
    if let Err(e) = built {
        tracing::error!("could not open the main window: {e}");
    }
}

/// Benchmark hook (bench/run.py navigate): visit typical pages in a loop, one every
/// `secs`, to measure memory growth across navigation. Drives the UI only through its
/// URL, so it needs no UI code.
fn bench_navigate(app: &AppHandle, secs: f64) {
    const ROUTES: &[&str] = &[
        "/explore",
        "/library/liked",
        "/search?q=jazz",
        "/browse/UC9ouIc5bVUPVzZ0X_JETPEA",
        "/browse/MPREb_U5udnReW3qL",
        "/library/playlists",
        "/library/history",
        "/search?q=rock",
        "/browse/VLLM",
        "/home",
    ];
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for route in ROUTES.iter().cycle() {
            tokio::time::sleep(std::time::Duration::from_secs_f64(secs)).await;
            if let Some(w) = app.get_webview_window(MAIN) {
                let _ = w.eval(format!("location.hash = {:?}", route));
            }
        }
    });
}

/// glibc gives each thread that allocates its own arena; GStreamer's streaming threads
/// and the runtime's workers then hold memory that is never reused. Two arenas cut
/// playback memory ~10% (BENCHMARKS.md). The variable reaches WebKit's child processes.
fn limit_malloc_arenas() {
    if std::env::var_os("MALLOC_ARENA_MAX").is_some() {
        return; // the user's choice wins (and glibc already applied it)
    }
    // SAFETY: still single-threaded (called at the top of main).
    unsafe { std::env::set_var("MALLOC_ARENA_MAX", "2") };
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: mallopt is safe to call at any time; M_ARENA_MAX is a valid parameter.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
}

pub fn quit(app: &AppHandle) {
    app.state::<AppState>().quitting.store(true, Ordering::SeqCst);
    app.exit(0);
}

/// Player and queue changes → UI events. Only emitted while the window exists.
fn forward_events(app: &AppHandle, player: &PlayerHandle) {
    let (app1, mut state) = (app.clone(), player.state.clone());
    tauri::async_runtime::spawn(async move {
        let mut index = None;
        while state.changed().await.is_ok() {
            let s = state.borrow_and_update().clone();
            if s.index != index {
                index = s.index;
                memory::trim_soon(); // the previous track's pipeline buffers were just freed
            }
            if s.status == player::Status::Playing && s.position > 0.0 {
                timing::mark("first_audio");
            }
            if app1.get_webview_window(MAIN).is_some() {
                let _ = app1.emit_to(MAIN, "player-state", &s);
            }
        }
    });
    let (app2, mut queue) = (app.clone(), player.queue.clone());
    tauri::async_runtime::spawn(async move {
        while queue.changed().await.is_ok() {
            let q = queue.borrow_and_update().clone();
            if app2.get_webview_window(MAIN).is_some() {
                let _ = app2.emit_to(MAIN, "queue", &*q);
            }
        }
    });
}
