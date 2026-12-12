//! Playback controller behaviour with a fake engine and a fake resolver (no network).
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use auris_core::Error;
use auris_core::innertube::Api;
use auris_core::model::Track;
use auris_core::player::{self, AudioEngine, Command, Config, EngineEvent, EngineEventKind, PlayerHandle, Saved, Status};
use auris_core::queue::{Queue, Source};
use auris_core::resolver::{Stream, StreamSource};
use auris_core::store::Paths;
use tokio::sync::mpsc;

#[derive(Debug, Clone, PartialEq)]
enum Call {
    Load { url: String, start: f64, token: u64 },
    Play,
    Pause,
    Stop,
    Seek(f64),
    Volume(f64),
}

#[derive(Clone, Default)]
struct Shared {
    calls: Arc<Mutex<Vec<Call>>>,
    position: Arc<Mutex<f64>>,
    token: Arc<Mutex<u64>>,
}

struct FakeEngine {
    s: Shared,
}

impl AudioEngine for FakeEngine {
    fn load(&mut self, url: &str, start: f64, _autoplay: bool, token: u64) {
        *self.s.token.lock().unwrap() = token;
        *self.s.position.lock().unwrap() = start;
        self.s.calls.lock().unwrap().push(Call::Load {
            url: url.into(),
            start,
            token,
        });
    }
    fn play(&mut self) {
        self.s.calls.lock().unwrap().push(Call::Play);
    }
    fn pause(&mut self) {
        self.s.calls.lock().unwrap().push(Call::Pause);
    }
    fn stop(&mut self) {
        self.s.calls.lock().unwrap().push(Call::Stop);
    }
    fn seek(&mut self, secs: f64) {
        *self.s.position.lock().unwrap() = secs;
        self.s.calls.lock().unwrap().push(Call::Seek(secs));
    }
    fn set_volume(&mut self, v: f64) {
        self.s.calls.lock().unwrap().push(Call::Volume(v));
    }
    fn position(&self) -> Option<f64> {
        Some(*self.s.position.lock().unwrap())
    }
}

/// Behaviour per video id: delay, then a URL or an error.
#[derive(Clone)]
enum Plan {
    Ok(u64),
    Unplayable,
    NetworkThenOk(Arc<Mutex<u32>>),
}

struct FakeResolver {
    plans: HashMap<String, Plan>,
}

impl StreamSource for FakeResolver {
    fn resolve(&self, id: &str) -> impl std::future::Future<Output = auris_core::Result<Stream>> + Send {
        let plan = self.plans.get(id).cloned().unwrap_or(Plan::Ok(0));
        let id = id.to_owned();
        async move {
            let stream = |id: &str| Stream {
                video_id: id.into(),
                url: format!("https://media/{id}"),
                itag: 774,
                mime: "audio/webm".into(),
                bitrate: 256000,
                content_length: None,
                duration_secs: Some(200),
                loudness_db: None,
                expires_at: u64::MAX,
                tracking: None,
            };
            match plan {
                Plan::Ok(ms) => {
                    tokio::time::sleep(Duration::from_millis(ms)).await;
                    Ok(stream(&id))
                }
                Plan::Unplayable => Err(Error::Unplayable("blocked".into())),
                Plan::NetworkThenOk(fails) => {
                    let mut f = fails.lock().unwrap();
                    if *f > 0 {
                        *f -= 1;
                        Err(Error::Network("offline".into()))
                    } else {
                        Ok(stream(&id))
                    }
                }
            }
        }
    }
    fn invalidate(&self, _: &str) {}
}

fn track(id: &str) -> Track {
    Track {
        video_id: id.into(),
        title: id.into(),
        artists: vec![],
        album: None,
        duration_secs: Some(200),
        thumbnails: vec![],
        explicit: false,
        like_status: None,
    }
}

struct Harness {
    h: PlayerHandle,
    s: Shared,
    ev: mpsc::UnboundedSender<EngineEvent>,
    saved: Arc<Mutex<Option<Saved>>>,
}

impl Harness {
    fn new(plans: &[(&str, Plan)], saved: Option<Saved>) -> Harness {
        let dir = std::env::temp_dir().join(format!("auris-player-test-{}", fastrand::u64(..)));
        let api = Api::new(&Paths::under(&dir), None).unwrap();
        let s = Shared::default();
        let (ev, rx) = mpsc::unbounded_channel();
        let resolver = Arc::new(FakeResolver {
            plans: plans.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(),
        });
        let store = Arc::new(Mutex::new(None));
        let store2 = store.clone();
        let save = Box::new(move |s: &Saved| *store2.lock().unwrap() = Some(s.clone()));
        let config = Config {
            tick: Duration::from_millis(20),
            max_skip_streak: 3,
            save_every: Duration::from_millis(0),
            report_plays: false,
        };
        let (h, _task) = player::spawn(api, resolver, FakeEngine { s: s.clone() }, rx, saved, save, config);
        Harness { h, s, ev, saved: store }
    }

    fn emit(&self, kind: EngineEventKind) {
        let token = *self.s.token.lock().unwrap();
        self.ev.send(EngineEvent { token, kind }).unwrap();
    }

    async fn wait(&mut self, what: &str, f: impl Fn(&player::PlayerState) -> bool) {
        let ok = tokio::time::timeout(Duration::from_secs(30), self.h.state.wait_for(|s| f(s)))
            .await
            .is_ok();
        assert!(ok, "timed out waiting for {what}; state = {:?}", *self.h.state.borrow());
    }

    fn loads(&self) -> Vec<String> {
        self.s
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter_map(|c| if let Call::Load { url, .. } = c { Some(url.clone()) } else { None })
            .collect()
    }
}

#[tokio::test]
async fn plays_through_queue_and_ends() {
    let mut t = Harness::new(&[], None);
    t.h.send(Command::PlayTracks {
        tracks: vec![track("a"), track("b")],
        start: 0,
        source: Source::default(),
    });
    t.wait("a loaded", |s| {
        s.status == Status::Loading && s.track.as_ref().is_some_and(|t| t.video_id == "a")
    })
    .await;
    t.wait("stream info", |s| s.stream.is_some()).await;
    t.emit(EngineEventKind::Playing);
    t.wait("playing a", |s| s.status == Status::Playing).await;
    t.emit(EngineEventKind::Ended);
    t.wait("b loading", |s| s.track.as_ref().is_some_and(|t| t.video_id == "b")).await;
    t.wait("b loaded", |s| s.stream.is_some()).await;
    t.emit(EngineEventKind::Playing);
    t.wait("playing b", |s| s.status == Status::Playing && s.index == Some(1)).await;
    t.emit(EngineEventKind::Ended);
    t.wait("ended", |s| s.status == Status::Ended).await;
    assert_eq!(t.loads(), ["https://media/a", "https://media/b"]);
}

#[tokio::test]
async fn late_resolution_of_skipped_track_is_ignored() {
    let mut t = Harness::new(&[("slow", Plan::Ok(300)), ("fast", Plan::Ok(0))], None);
    t.h.send(Command::PlayTracks {
        tracks: vec![track("slow"), track("fast")],
        start: 0,
        source: Source::default(),
    });
    t.h.send(Command::Next);
    t.wait("fast loaded", |s| s.stream.is_some() && s.index == Some(1)).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(t.loads(), ["https://media/fast"], "the slow result must not load");
    // Events tagged with an old token are ignored too.
    t.ev.send(EngineEvent {
        token: 0,
        kind: EngineEventKind::Ended,
    })
    .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(t.h.state.borrow().index, Some(1));
}

#[tokio::test]
async fn unplayable_tracks_are_skipped_with_error_shown() {
    let mut t = Harness::new(&[("bad", Plan::Unplayable)], None);
    t.h.send(Command::PlayTracks {
        tracks: vec![track("bad"), track("good")],
        start: 0,
        source: Source::default(),
    });
    t.wait("skipped to good", |s| s.index == Some(1) && s.stream.is_some()).await;
    assert_eq!(t.loads(), ["https://media/good"]);
}

#[tokio::test]
async fn skip_streak_is_capped() {
    let plans: Vec<(&str, Plan)> = ["a", "b", "c", "d", "e"].iter().map(|x| (*x, Plan::Unplayable)).collect();
    let mut t = Harness::new(&plans, None);
    t.h.send(Command::PlayTracks {
        tracks: ["a", "b", "c", "d", "e"].iter().map(|x| track(x)).collect(),
        start: 0,
        source: Source::default(),
    });
    t.wait("stopped with error", |s| s.status == Status::Error).await;
    assert_eq!(t.h.state.borrow().index, Some(2), "stops after max_skip_streak (3) failures");
}

#[tokio::test(start_paused = true)]
async fn network_failure_retries_same_track() {
    let fails = Arc::new(Mutex::new(2));
    let mut t = Harness::new(&[("a", Plan::NetworkThenOk(fails))], None);
    t.h.send(Command::PlayTracks {
        tracks: vec![track("a"), track("b")],
        start: 0,
        source: Source::default(),
    });
    t.wait("network error", |s| s.status == Status::Error).await;
    t.wait("recovered", |s| s.stream.is_some() && s.index == Some(0)).await;
    assert_eq!(t.loads(), ["https://media/a"]);
}

#[tokio::test]
async fn engine_error_reloads_at_position() {
    let mut t = Harness::new(&[], None);
    t.h.send(Command::PlayTracks {
        tracks: vec![track("a")],
        start: 0,
        source: Source::default(),
    });
    t.wait("loaded", |s| s.stream.is_some()).await;
    t.emit(EngineEventKind::Playing);
    *t.s.position.lock().unwrap() = 42.0;
    t.emit(EngineEventKind::Error("connection reset".into()));
    t.wait("reloaded", |s| s.status == Status::Loading || s.stream.is_some()).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let calls = t.s.calls.lock().unwrap().clone();
    let reload = calls.iter().filter(|c| matches!(c, Call::Load { .. })).nth(1).cloned();
    assert!(
        matches!(reload, Some(Call::Load { start, .. }) if (start - 42.0).abs() < 0.01),
        "{calls:?}"
    );
}

#[tokio::test]
async fn restores_saved_queue_paused_and_resumes_at_position() {
    let mut q = Queue::default();
    q.replace(vec![track("a"), track("b")], 1, Source::default());
    let mut t = Harness::new(
        &[],
        Some(Saved {
            queue: q,
            position: 33.0,
            volume: Some(0.5),
        }),
    );
    t.wait("restored", |s| {
        s.status == Status::Paused && s.index == Some(1) && s.position == 33.0 && s.volume == 0.5
    })
    .await;
    assert!(t.loads().is_empty(), "nothing loads until the user presses play");
    t.h.send(Command::Toggle);
    t.wait("loaded", |s| s.stream.is_some()).await;
    let calls = t.s.calls.lock().unwrap().clone();
    assert!(calls.iter().any(|c| matches!(c, Call::Load { start, .. } if *start == 33.0)), "{calls:?}");
}

#[tokio::test]
async fn previous_restarts_track_after_five_seconds() {
    let mut t = Harness::new(&[], None);
    t.h.send(Command::PlayTracks {
        tracks: vec![track("a"), track("b")],
        start: 1,
        source: Source::default(),
    });
    t.wait("loaded", |s| s.stream.is_some()).await;
    t.emit(EngineEventKind::Playing);
    *t.s.position.lock().unwrap() = 30.0;
    t.wait("position", |s| s.position == 30.0).await;
    t.h.send(Command::Previous);
    t.wait("seeked to 0", |s| s.position == 0.0 && s.index == Some(1)).await;
    t.h.send(Command::Previous);
    t.wait("previous track", |s| s.index == Some(0)).await;
}

#[tokio::test]
async fn persists_queue_and_volume() {
    let mut t = Harness::new(&[], None);
    t.h.send(Command::SetVolume(0.3));
    t.h.send(Command::Enqueue {
        tracks: vec![track("x")],
        next: false,
    });
    t.wait("enqueued", |s| s.track.is_some()).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let saved = t.saved.lock().unwrap().clone().expect("saved");
    assert_eq!(saved.volume, Some(0.3));
    assert_eq!(saved.queue.tracks.len(), 1);
}
