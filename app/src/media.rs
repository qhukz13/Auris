//! MPRIS (media keys, Xfce/GNOME/KDE media widgets, playerctl) through souvlaki.
//! Metadata is sent on track change; playback state on status change or seek only:
//! MPRIS clients interpolate the position themselves.

use std::time::Duration;

use auris_core::player::{Command, PlayerHandle, PlayerState, Status};
use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection};
use tauri::AppHandle;

pub fn start(app: &AppHandle, player: PlayerHandle) {
    let config = PlatformConfig { dbus_name: "auris", display_name: "Auris", hwnd: None };
    let mut controls = match MediaControls::new(config) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("MPRIS unavailable: {e:?}");
            return;
        }
    };
    let (p, app2) = (player.clone(), app.clone());
    let attached = controls.attach(move |e: MediaControlEvent| {
        let pos = p.state.borrow().position;
        let c = match e {
            MediaControlEvent::Play => Command::Play,
            MediaControlEvent::Pause => Command::Pause,
            MediaControlEvent::Toggle => Command::Toggle,
            MediaControlEvent::Next => Command::Next,
            MediaControlEvent::Previous => Command::Previous,
            MediaControlEvent::Stop => Command::Stop,
            MediaControlEvent::SetPosition(MediaPosition(d)) => Command::Seek(d.as_secs_f64()),
            MediaControlEvent::Seek(SeekDirection::Forward) => Command::Seek(pos + 10.0),
            MediaControlEvent::Seek(SeekDirection::Backward) => Command::Seek((pos - 10.0).max(0.0)),
            MediaControlEvent::SeekBy(SeekDirection::Forward, d) => Command::Seek(pos + d.as_secs_f64()),
            MediaControlEvent::SeekBy(SeekDirection::Backward, d) => Command::Seek((pos - d.as_secs_f64()).max(0.0)),
            MediaControlEvent::SetVolume(v) => Command::SetVolume(v),
            MediaControlEvent::Raise => {
                crate::show_main(&app2);
                return;
            }
            MediaControlEvent::Quit => {
                crate::quit(&app2);
                return;
            }
            _ => return,
        };
        p.send(c);
    });
    if let Err(e) = attached {
        tracing::warn!("MPRIS attach failed: {e:?}");
        return;
    }
    let mut state = player.state.clone();
    tauri::async_runtime::spawn(async move {
        let mut last: Option<PlayerState> = None;
        while state.changed().await.is_ok() {
            let s = state.borrow_and_update().clone();
            let prev = last.as_ref();
            if prev.map(|p| (&p.track, p.duration)) != Some((&s.track, s.duration)) {
                let t = s.track.as_ref();
                let artist = t.map(|t| t.artist_line());
                let cover = t.and_then(|t| t.thumbnails.last()).map(|th| th.url.clone());
                let _ = controls.set_metadata(MediaMetadata {
                    title: t.map(|t| t.title.as_str()),
                    artist: artist.as_deref(),
                    album: t.and_then(|t| t.album.as_ref()).map(|a| a.name.as_str()),
                    cover_url: cover.as_deref(),
                    duration: s.duration.map(Duration::from_secs_f64),
                });
            }
            let jumped = prev.is_some_and(|p| (s.position - p.position).abs() > 3.0);
            if prev.map(|p| p.status) != Some(s.status) || jumped {
                let progress = Some(MediaPosition(Duration::from_secs_f64(s.position.max(0.0))));
                let pb = match s.status {
                    Status::Playing | Status::Buffering | Status::Loading => MediaPlayback::Playing { progress },
                    Status::Paused => MediaPlayback::Paused { progress },
                    _ => MediaPlayback::Stopped,
                };
                let _ = controls.set_playback(pb);
            }
            last = Some(s);
        }
    });
}
