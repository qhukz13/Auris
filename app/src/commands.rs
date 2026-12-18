//! Every request the UI can make. The TypeScript side is `ui/src/ipc.ts`; keep both in
//! sync (and `build.rs` / `capabilities/main.json` when adding a command).
//!
//! Errors reach the UI as `{ kind, message }` (`ErrorKind` from auris-core plus
//! "invalid" for bad arguments).

use std::sync::Arc;

use auris_core::model::{LikeStatus, Page, Track, WatchTarget};
use auris_core::pages::{self, ContinuationKind, LibrarySection};
use auris_core::player::{Command, PlayerState};
use auris_core::queue::{Queue, Repeat, Source};
use auris_core::Error;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::AppState;
use crate::session::{self, SessionInfo};

#[derive(Debug, Serialize)]
pub struct CmdError {
    kind: String,
    message: String,
}

impl From<Error> for CmdError {
    fn from(e: Error) -> Self {
        let kind = serde_json::to_value(e.kind()).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_else(|| "other".into());
        CmdError { kind, message: e.to_string() }
    }
}

fn invalid(msg: &str) -> CmdError {
    CmdError { kind: "invalid".into(), message: msg.into() }
}

type R<T> = Result<T, CmdError>;

pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        get_snapshot,
        downloads,
        download_track,
        remove_download,
        sign_in,
        sign_out,
        home,
        explore,
        library,
        browse,
        crate::lyrics::lyrics,
        search,
        continuation,
        play,
        play_tracks,
        enqueue,
        player,
        seek,
        set_volume,
        set_repeat,
        queue_jump,
        queue_remove,
        queue_move,
        rate_song,
        rate_playlist,
        library_toggle,
        playlist_add,
        playlist_remove,
        playlist_create,
        playlist_delete,
        ui_ready,
    ]
}

/// The UI has rendered its first view (startup timing; see bench/).
#[tauri::command]
fn ui_ready() {
    crate::timing::mark("ui_ready");
}

/// Everything the UI needs to render its first frame.
#[derive(Serialize)]
pub struct Snapshot {
    session: SessionInfo,
    player: PlayerState,
    queue: Arc<Queue>,
}

#[tauri::command]
fn get_snapshot(st: State<'_, AppState>) -> Snapshot {
    Snapshot { session: st.sessions.info(), player: st.player.state.borrow().clone(), queue: st.player.queue.borrow().clone() }
}

/// Page responses are the largest allocations; trim once they're freed.
fn page(r: auris_core::Result<Page>) -> R<Page> {
    crate::memory::trim_soon();
    Ok(r?)
}

// ---- session ------------------------------------------------------------------------------

#[tauri::command]
fn sign_in(app: AppHandle) -> R<()> {
    session::open_login(&app).map_err(|e| CmdError { kind: "other".into(), message: e })
}

#[tauri::command]
async fn sign_out(st: State<'_, AppState>) -> R<()> {
    st.player.send(Command::Stop);
    st.sessions.sign_out().await.map_err(|e| CmdError { kind: "storage".into(), message: e })
}

// ---- pages --------------------------------------------------------------------------------

#[tauri::command]
async fn home(st: State<'_, AppState>, params: Option<String>) -> R<Page> {
    page(pages::home(&st.api, params.as_deref()).await)
}

#[tauri::command]
async fn explore(st: State<'_, AppState>) -> R<Page> {
    page(pages::explore(&st.api).await)
}

#[tauri::command]
async fn library(st: State<'_, AppState>, section: LibrarySection) -> R<Page> {
    page(pages::library(&st.api, section).await)
}

#[tauri::command]
async fn browse(st: State<'_, AppState>, browse_id: String, params: Option<String>) -> R<Page> {
    if browse_id.is_empty() {
        return Err(invalid("empty browse id"));
    }
    page(pages::browse(&st.api, &browse_id, params.as_deref()).await)
}

#[tauri::command]
async fn search(st: State<'_, AppState>, query: String, params: Option<String>) -> R<Page> {
    let q = query.trim();
    if q.is_empty() {
        return Err(invalid("empty query"));
    }
    page(pages::search(&st.api, q, params.as_deref()).await)
}

#[tauri::command]
async fn continuation(st: State<'_, AppState>, token: String, kind: ContinuationKind) -> R<Page> {
    page(pages::continuation(&st.api, &token, kind).await)
}

// ---- playback -----------------------------------------------------------------------------

#[tauri::command]
async fn downloads(st: State<'_, AppState>) -> R<Vec<Track>> {
    Ok(st.resolver.downloads.list(&st.api)?)
}

#[tauri::command]
async fn download_track(st: State<'_, AppState>, track: Track) -> R<()> {
    Ok(st.resolver.downloads.save(&st.api, &st.resolver, track).await?)
}

#[tauri::command]
async fn remove_download(st: State<'_, AppState>, video_id: String) -> R<()> {
    Ok(st.resolver.downloads.remove(&st.api, &video_id).await?)
}

/// Play a song (with its radio), an album, a playlist or a mix.
#[tauri::command]
fn play(st: State<'_, AppState>, target: WatchTarget) -> R<()> {
    if target.video_id.is_none() && target.playlist_id.is_none() {
        return Err(invalid("nothing to play"));
    }
    st.player.send(Command::PlayWatch(target));
    Ok(())
}

/// Play exactly these tracks (e.g. a page's list), starting at `start`.
#[tauri::command]
fn play_tracks(st: State<'_, AppState>, tracks: Vec<Track>, start: usize) -> R<()> {
    if start >= tracks.len() {
        return Err(invalid("start out of range"));
    }
    st.player.send(Command::PlayTracks { tracks, start, source: Source::default() });
    Ok(())
}

#[tauri::command]
fn enqueue(st: State<'_, AppState>, tracks: Vec<Track>, next: bool) -> R<()> {
    st.player.send(Command::Enqueue { tracks, next });
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlayerAction {
    Toggle,
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    Shuffle,
    Clear,
}

#[tauri::command]
fn player(st: State<'_, AppState>, action: PlayerAction) -> R<()> {
    st.player.send(match action {
        PlayerAction::Toggle => Command::Toggle,
        PlayerAction::Play => Command::Play,
        PlayerAction::Pause => Command::Pause,
        PlayerAction::Stop => Command::Stop,
        PlayerAction::Next => Command::Next,
        PlayerAction::Previous => Command::Previous,
        PlayerAction::Shuffle => Command::Shuffle,
        PlayerAction::Clear => Command::Clear,
    });
    Ok(())
}

#[tauri::command]
fn seek(st: State<'_, AppState>, seconds: f64) -> R<()> {
    if !seconds.is_finite() {
        return Err(invalid("bad position"));
    }
    st.player.send(Command::Seek(seconds));
    Ok(())
}

#[tauri::command]
fn set_volume(st: State<'_, AppState>, volume: f64) -> R<()> {
    if !volume.is_finite() {
        return Err(invalid("bad volume"));
    }
    st.player.send(Command::SetVolume(volume));
    Ok(())
}

#[tauri::command]
fn set_repeat(st: State<'_, AppState>, mode: Repeat) -> R<()> {
    st.player.send(Command::SetRepeat(mode));
    Ok(())
}

#[tauri::command]
fn queue_jump(st: State<'_, AppState>, index: usize) -> R<()> {
    st.player.send(Command::Jump(index));
    Ok(())
}

#[tauri::command]
fn queue_remove(st: State<'_, AppState>, index: usize) -> R<()> {
    st.player.send(Command::Remove(index));
    Ok(())
}

#[tauri::command]
fn queue_move(st: State<'_, AppState>, from: usize, to: usize) -> R<()> {
    st.player.send(Command::Move { from, to });
    Ok(())
}

// ---- library edits --------------------------------------------------------------------------

#[tauri::command]
async fn rate_song(st: State<'_, AppState>, video_id: String, status: LikeStatus) -> R<()> {
    st.api.rate_song(&video_id, status).await?;
    st.player.send(Command::SetLike { video_id, status });
    Ok(())
}

#[tauri::command]
async fn rate_playlist(st: State<'_, AppState>, playlist_id: String, status: LikeStatus) -> R<()> {
    Ok(st.api.rate_playlist(&playlist_id, status).await?)
}

/// Add to / remove from the library with a token from `Item.library`.
#[tauri::command]
async fn library_toggle(st: State<'_, AppState>, token: String) -> R<()> {
    Ok(st.api.feedback(&token).await?)
}

#[tauri::command]
async fn playlist_add(st: State<'_, AppState>, playlist_id: String, video_ids: Vec<String>) -> R<()> {
    Ok(st.api.playlist_add(&playlist_id, &video_ids).await?)
}

#[tauri::command]
async fn playlist_remove(st: State<'_, AppState>, playlist_id: String, video_id: String, set_video_id: String) -> R<()> {
    Ok(st.api.playlist_remove(&playlist_id, &video_id, &set_video_id).await?)
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Privacy {
    Private,
    Unlisted,
    Public,
}

#[tauri::command]
async fn playlist_create(st: State<'_, AppState>, title: String, description: Option<String>, privacy: Privacy, video_ids: Vec<String>) -> R<String> {
    if title.trim().is_empty() {
        return Err(invalid("empty title"));
    }
    let p = match privacy {
        Privacy::Private => "PRIVATE",
        Privacy::Unlisted => "UNLISTED",
        Privacy::Public => "PUBLIC",
    };
    Ok(st.api.playlist_create(title.trim(), description.as_deref().unwrap_or(""), p, &video_ids).await?)
}

#[tauri::command]
async fn playlist_delete(st: State<'_, AppState>, playlist_id: String) -> R<()> {
    Ok(st.api.playlist_delete(&playlist_id).await?)
}
