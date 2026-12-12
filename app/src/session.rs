//! Sign-in, sign-out and session persistence.
//!
//! Sign-in opens Google's own sign-in page in a separate, private (non-persistent)
//! WebView window. The app never sees the password: once the flow lands on
//! music.youtube.com, the youtube.com cookies are read from that WebView, the window
//! is closed (its private data dies with it), and the session is stored by
//! `SessionStore` (Secret Service or a 0600 file).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use auris_core::innertube::Api;
use auris_core::model::Account;
use auris_core::pages;
use auris_core::player::Command;
use auris_core::session::Session;
use auris_core::store::{Backend, SessionStore};
use serde::Serialize;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::{AppState, MAIN};

const LOGIN: &str = "login";
const LOGIN_URL: &str = "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    SignedOut,
    SigningIn,
    SignedIn,
    /// The stored session was rejected; the user must sign in again.
    Expired,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub status: Status,
    pub account: Option<Account>,
    /// Where the session is kept ("secret-service" or "file").
    pub storage: Option<Backend>,
}

pub struct Sessions {
    app: AppHandle,
    api: Api,
    store: Arc<SessionStore>,
    info: Mutex<SessionInfo>,
    /// The last session we persisted, to skip redundant writes.
    saved: Mutex<Option<Session>>,
}

impl Sessions {
    pub fn new(app: AppHandle, api: Api, store: Arc<SessionStore>, backend: Option<Backend>) -> Sessions {
        let signed_in = api.is_signed_in();
        Sessions {
            app,
            saved: Mutex::new(api.session()),
            api,
            store,
            info: Mutex::new(SessionInfo { status: if signed_in { Status::SignedIn } else { Status::SignedOut }, account: None, storage: backend }),
        }
    }

    pub fn info(&self) -> SessionInfo {
        self.info.lock().unwrap().clone()
    }

    fn update(&self, f: impl FnOnce(&mut SessionInfo)) {
        let info = {
            let mut i = self.info.lock().unwrap();
            f(&mut i);
            i.clone()
        };
        let _ = self.app.emit_to(MAIN, "session", &info);
    }

    pub async fn sign_out(&self) -> Result<(), String> {
        self.store.clear().await.map_err(|e| e.to_string())?;
        *self.saved.lock().unwrap() = None;
        self.api.set_session(None);
        self.update(|i| *i = SessionInfo { status: Status::SignedOut, account: None, storage: None });
        Ok(())
    }

    async fn complete(&self, session: Session) {
        let backend = match self.store.save(&session).await {
            Ok(b) => Some(b),
            Err(e) => {
                tracing::error!("could not store the session: {e}");
                None
            }
        };
        *self.saved.lock().unwrap() = Some(session.clone());
        self.api.set_session(Some(session));
        self.update(|i| *i = SessionInfo { status: Status::SignedIn, account: None, storage: backend });
        self.app.state::<AppState>().player.send(Command::SessionChanged);
        self.refresh_account().await;
        let r = self.app.state::<AppState>().resolver.clone();
        if let Err(e) = r.warm_up().await {
            tracing::info!("solver warm-up after sign-in: {e}");
        }
    }

    async fn refresh_account(&self) {
        match pages::account(&self.api).await {
            Ok(a) => self.update(|i| i.account = Some(a)),
            Err(auris_core::Error::SessionExpired) => {} // handled by the watcher
            Err(e) => tracing::info!("could not read account info: {e}"),
        }
    }
}

/// Background work: account info at start, and persisting rotated cookies / noticing
/// expiry whenever the API reports a session change.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let st = app.state::<AppState>();
        let s = &st.sessions;
        if s.api.is_signed_in() {
            s.refresh_account().await;
        }
        loop {
            s.api.session_changed().await;
            let current = s.api.session();
            let previous = s.saved.lock().unwrap().clone();
            match (current, previous) {
                (Some(cur), prev) if Some(&cur) != prev.as_ref() => {
                    // Rotated cookies: persist so the session outlives restarts.
                    if s.store.save(&cur).await.is_ok() {
                        *s.saved.lock().unwrap() = Some(cur);
                    }
                }
                (None, Some(_)) if s.info().status == Status::SignedIn => {
                    tracing::warn!("session expired");
                    s.update(|i| {
                        i.status = Status::Expired;
                        i.account = None;
                    });
                }
                _ => {}
            }
        }
    });
}

/// Open the sign-in window (or focus it).
pub fn open_login(app: &AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(LOGIN) {
        let _ = w.set_focus();
        return Ok(());
    }
    let url = LOGIN_URL.parse().map_err(|e| format!("{e}"))?;
    let handle = app.clone();
    WebviewWindowBuilder::new(app, LOGIN, WebviewUrl::External(url))
        .title("Sign in to YouTube Music")
        .inner_size(520.0, 720.0)
        // Private: nothing from this WebView is written to disk.
        .incognito(true)
        .on_page_load(move |w, payload| {
            if payload.event() == PageLoadEvent::Finished && payload.url().host_str() == Some("music.youtube.com") {
                let app = handle.clone();
                let w = w.clone();
                tauri::async_runtime::spawn(async move { capture(app, w).await });
            }
        })
        .build()
        .map_err(|e| e.to_string())?;
    app.state::<AppState>().sessions.update(|i| i.status = Status::SigningIn);
    // If the user closes the window without finishing, go back to the previous status.
    if let Some(w) = app.get_webview_window(LOGIN) {
        let app = app.clone();
        w.on_window_event(move |e| {
            if matches!(e, tauri::WindowEvent::Destroyed) {
                let st = app.state::<AppState>();
                if st.sessions.info().status == Status::SigningIn {
                    let signed = st.api.is_signed_in();
                    st.sessions.update(|i| i.status = if signed { Status::SignedIn } else { Status::SignedOut });
                }
            }
        });
    }
    Ok(())
}

async fn capture(app: AppHandle, w: tauri::WebviewWindow) {
    let url: url::Url = "https://music.youtube.com/".parse().expect("static url");
    // Cookies set by the last redirect may land a moment after the page event.
    for _ in 0..10 {
        let cookies = match w.cookies_for_url(url.clone()) {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("could not read sign-in cookies: {e}");
                return;
            }
        };
        let pairs = cookies.iter().map(|c| (c.name().to_owned(), c.value().to_owned()));
        if let Some(session) = Session::from_pairs(pairs) {
            tracing::info!(cookies = session.cookie_names().len(), "signed in");
            if let Some(win) = app.get_webview_window(LOGIN) {
                let _ = win.destroy();
            }
            let st = app.state::<AppState>();
            st.sessions.complete(session).await;
            crate::show_main(&app);
            return;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    tracing::info!("reached YouTube Music without a session cookie (not signed in yet)");
}
