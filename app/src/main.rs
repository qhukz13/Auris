//! Auris desktop shell: wires the core (session, API, player) to the WebView UI, the
//! tray and MPRIS. UI ↔ backend contract: `commands.rs` (requests) and the events
//! emitted here (`player-state`, `queue`, `session`). See CODEX_HANDOFF.md.

mod commands;
mod media;
mod session;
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

    let hidden = std::env::args().any(|a| a == "--hidden");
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
                player::spawn(api.clone(), resolver.clone(), engine, ev_rx, saved, save, player::Config::default())
            });

            let sessions = session::Sessions::new(handle.clone(), api.clone(), store, backend);
            app.manage(AppState { api: api.clone(), player: player.clone(), resolver: resolver.clone(), sessions, quitting: AtomicBool::new(false) });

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

            if !hidden {
                show_main(&handle);
            }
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
        .build();
    if let Err(e) = built {
        tracing::error!("could not open the main window: {e}");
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
        while state.changed().await.is_ok() {
            let s = state.borrow_and_update().clone();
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
