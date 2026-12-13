//! Playback control: one task owns the queue, the audio engine and listening reports.
//!
//! Everything reaches it as a message: commands from the app, events from the engine,
//! and results of the async work it starts (stream resolution, queue fetches). Each
//! piece of async work carries the generation it was started for, so a late result
//! from a track the user already skipped is ignored instead of acting on the new one.
//!
//! State goes out through `watch` channels: [`PlayerState`] (status, position, ...)
//! and the [`Queue`]. The audio engine is a trait so this logic is tested without
//! GStreamer.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};

use crate::error::{Error, ErrorKind};
use crate::innertube::Api;
use crate::model::{LikeStatus, Track, WatchTarget};
use crate::parse;
use crate::queue::{Queue, Repeat, Source};
use crate::resolver::{Stream, StreamSource, Tracking};

/// What plays audio. Implemented over GStreamer in `auris-player`; faked in tests.
/// Methods must not block. The engine reports back through the sender it was built
/// with, tagging each event with the `token` of the `load` it belongs to.
pub trait AudioEngine: Send + 'static {
    fn load(&mut self, url: &str, start_secs: f64, autoplay: bool, token: u64);
    fn play(&mut self);
    fn pause(&mut self);
    fn stop(&mut self);
    fn seek(&mut self, secs: f64);
    /// 0.0..=1.0, perceptual (the engine maps it to amplitude).
    fn set_volume(&mut self, volume: f64);
    fn position(&self) -> Option<f64>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct EngineEvent {
    pub token: u64,
    pub kind: EngineEventKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EngineEventKind {
    Playing,
    Paused,
    Buffering(u8),
    Duration(f64),
    Ended,
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    #[default]
    Idle,
    /// Resolving the stream / waiting for the engine.
    Loading,
    Playing,
    Paused,
    Buffering,
    /// The queue played to its end.
    Ended,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamInfo {
    pub itag: u64,
    pub mime: String,
    pub bitrate_kbps: u64,
    pub loudness_db: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerError {
    pub kind: ErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerState {
    pub sample_ms: u64,
    pub sequence: u64,
    pub status: Status,
    pub track: Option<Track>,
    pub index: Option<usize>,
    pub position: f64,
    pub duration: Option<f64>,
    pub volume: f64,
    pub repeat: Repeat,
    pub stream: Option<StreamInfo>,
    pub error: Option<PlayerError>,
}

impl Default for PlayerState {
    fn default() -> Self {
        PlayerState {
            sample_ms: 0,
            sequence: 0,
            status: Status::Idle,
            track: None,
            index: None,
            position: 0.0,
            duration: None,
            volume: 0.8,
            repeat: Repeat::Off,
            stream: None,
            error: None,
        }
    }
}

/// What survives a restart.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub queue: Queue,
    pub position: f64,
    pub volume: Option<f64>,
}

#[derive(Debug)]
pub enum Command {
    /// Build the queue from a watch target (song radio, album, playlist, mix).
    PlayWatch(WatchTarget),
    /// Play these tracks, starting at `start`; `source` continues after them.
    PlayTracks {
        tracks: Vec<Track>,
        start: usize,
        source: Source,
    },
    Enqueue {
        tracks: Vec<Track>,
        next: bool,
    },
    Toggle,
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    Seek(f64),
    SetVolume(f64),
    Jump(usize),
    Remove(usize),
    Move {
        from: usize,
        to: usize,
    },
    Shuffle,
    SetRepeat(Repeat),
    Clear,
    /// The app changed a song's like status; reflect it in queue and state.
    SetLike {
        video_id: String,
        status: LikeStatus,
    },
    /// Session changed (sign-in): retry a playback that failed for lack of it.
    SessionChanged,
    /// Persist now and stop the task.
    Shutdown,
}

enum Internal {
    Resolved {
        generation: u64,
        result: Result<Stream, Error>,
        start: f64,
        autoplay: bool,
    },
    Watch {
        result: Result<(Vec<Track>, usize, Source), Error>,
    },
    More {
        result: Result<(Vec<Track>, Source), Error>,
    },
    Retry {
        generation: u64,
    },
}

#[derive(Clone)]
pub struct PlayerHandle {
    tx: mpsc::UnboundedSender<Command>,
    pub state: watch::Receiver<PlayerState>,
    pub queue: watch::Receiver<Arc<Queue>>,
}

impl PlayerHandle {
    pub fn send(&self, c: Command) {
        let _ = self.tx.send(c);
    }
}

/// Persistence hook: called with the state to save (throttled, and on shutdown).
pub type SaveFn = Box<dyn Fn(&Saved) + Send>;

pub struct Config {
    pub tick: Duration,
    /// Max automatic skips in a row over unplayable tracks before stopping.
    pub max_skip_streak: u32,
    pub save_every: Duration,
    /// Report plays to YouTube (history, recommendations). Off for automated runs.
    pub report_plays: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            tick: Duration::from_secs(1),
            max_skip_streak: 5,
            save_every: Duration::from_secs(15),
            report_plays: true,
        }
    }
}

pub fn spawn<E: AudioEngine, R: StreamSource>(
    api: Api,
    resolver: Arc<R>,
    engine: E,
    engine_events: mpsc::UnboundedReceiver<EngineEvent>,
    saved: Option<Saved>,
    save: SaveFn,
    config: Config,
) -> (PlayerHandle, tokio::task::JoinHandle<()>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let mut st = PlayerState::default();
    let mut queue = Queue::default();
    if let Some(s) = saved {
        queue = s.queue;
        st.volume = s.volume.unwrap_or(st.volume).clamp(0.0, 1.0);
        st.track = queue.current_track().cloned();
        st.index = queue.current;
        st.position = s.position.max(0.0);
        st.duration = st.track.as_ref().and_then(|t| t.duration_secs).map(f64::from);
        st.repeat = queue.repeat;
        if st.track.is_some() {
            st.status = Status::Paused;
        }
    }
    let (state_tx, state_rx) = watch::channel(st.clone());
    let (queue_tx, queue_rx) = watch::channel(Arc::new(queue.clone()));
    let (itx, irx) = mpsc::unbounded_channel();
    let mut ctl = Ctl {
        api,
        resolver,
        engine,
        queue,
        st,
        generation: 0,
        loaded: false,
        itx,
        tracker: None,
        net_retries: 0,
        stream_retries: 0,
        skip_streak: 0,
        fetching_more: false,
        continue_after_more: false,
        prefetched: None,
        state_tx,
        queue_tx,
        save,
        dirty: false,
        last_save: Instant::now(),
        config,
    };
    ctl.engine.set_volume(ctl.st.volume);
    let task = tokio::spawn(async move { ctl.run(rx, irx, engine_events).await });
    (
        PlayerHandle {
            tx,
            state: state_rx,
            queue: queue_rx,
        },
        task,
    )
}

struct Ctl<E: AudioEngine, R: StreamSource> {
    api: Api,
    resolver: Arc<R>,
    engine: E,
    queue: Queue,
    st: PlayerState,
    /// Identifies the current load; bumped whenever another track (or retry) starts.
    generation: u64,
    /// The engine holds the current generation's stream.
    loaded: bool,
    itx: mpsc::UnboundedSender<Internal>,
    tracker: Option<Tracker>,
    net_retries: u32,
    stream_retries: u32,
    skip_streak: u32,
    fetching_more: bool,
    continue_after_more: bool,
    prefetched: Option<String>,
    state_tx: watch::Sender<PlayerState>,
    queue_tx: watch::Sender<Arc<Queue>>,
    save: SaveFn,
    dirty: bool,
    last_save: Instant,
    config: Config,
}

impl<E: AudioEngine, R: StreamSource> Ctl<E, R> {
    async fn run(
        &mut self,
        mut commands: mpsc::UnboundedReceiver<Command>,
        mut internal: mpsc::UnboundedReceiver<Internal>,
        mut engine: mpsc::UnboundedReceiver<EngineEvent>,
    ) {
        let mut tick = tokio::time::interval(self.config.tick);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                c = commands.recv() => match c {
                    Some(Command::Shutdown) | None => break,
                    Some(c) => self.command(c),
                },
                Some(i) = internal.recv() => self.internal(i),
                Some(e) = engine.recv() => self.engine_event(e),
                _ = tick.tick() => self.tick(),
            }
            self.publish();
        }
        if let Some(t) = self.tracker.take() {
            t.finish(&self.api, self.st.position);
        }
        self.engine.stop();
        self.persist();
    }

    // ---- commands ----------------------------------------------------------------------

    fn command(&mut self, c: Command) {
        tracing::debug!(?c, "player command");
        match c {
            Command::PlayWatch(target) => {
                self.set_loading_placeholder();
                let api = self.api.clone();
                let tx = self.itx.clone();
                tokio::spawn(async move {
                    let result = fetch_watch(&api, &target).await;
                    let _ = tx.send(Internal::Watch { result });
                });
            }
            Command::PlayTracks { tracks, start, source } => {
                self.queue.replace(tracks, start, source);
                self.start_current(0.0, true);
            }
            Command::Enqueue { tracks, next } => {
                let was_empty = self.queue.current.is_none();
                if next {
                    self.queue.insert_next(tracks)
                } else {
                    self.queue.append(tracks)
                }
                if was_empty {
                    self.sync_track_from_queue();
                    self.st.status = Status::Paused;
                }
            }
            Command::Toggle => match self.st.status {
                Status::Playing | Status::Buffering => self.engine.pause(),
                Status::Loading => {}
                _ => self.resume(),
            },
            Command::Play => {
                if !matches!(self.st.status, Status::Playing | Status::Buffering | Status::Loading) {
                    self.resume()
                }
            }
            Command::Pause => {
                if self.loaded {
                    self.engine.pause()
                }
            }
            Command::Stop => {
                self.close_tracker();
                self.engine.stop();
                self.loaded = false;
                self.generation += 1;
                self.st.status = if self.st.track.is_some() { Status::Paused } else { Status::Idle };
                self.st.position = 0.0;
            }
            Command::Next => self.next(false),
            Command::Previous => {
                if self.st.position > 5.0 && self.loaded {
                    self.seek(0.0);
                } else if self.queue.back().is_some() {
                    self.start_current(0.0, true);
                }
            }
            Command::Seek(s) => self.seek(s),
            Command::SetVolume(v) => {
                self.st.volume = v.clamp(0.0, 1.0);
                self.engine.set_volume(self.st.volume);
                self.dirty = true;
            }
            Command::Jump(i) => {
                if self.queue.jump(i).is_some() {
                    self.start_current(0.0, true);
                }
            }
            Command::Remove(i) => {
                if self.queue.remove(i) {
                    if self.queue.current.is_some() {
                        self.start_current(0.0, matches!(self.st.status, Status::Playing | Status::Buffering | Status::Loading));
                    } else {
                        self.stop_all();
                    }
                }
            }
            Command::Move { from, to } => self.queue.move_track(from, to),
            Command::Shuffle => self.queue.shuffle_upcoming(&mut fastrand::Rng::new()),
            Command::SetRepeat(r) => {
                self.queue.set_repeat(r);
                self.st.repeat = r;
            }
            Command::Clear => {
                self.queue.clear();
                self.stop_all();
            }
            Command::SetLike { video_id, status } => {
                for t in self.queue.tracks.iter_mut().filter(|t| t.video_id == video_id) {
                    t.like_status = Some(status);
                }
                if let Some(t) = self.st.track.as_mut().filter(|t| t.video_id == video_id) {
                    t.like_status = Some(status);
                }
                self.queue.version += 1;
            }
            Command::SessionChanged => {
                if self.st.status == Status::Error
                    && self
                        .st
                        .error
                        .as_ref()
                        .is_some_and(|e| matches!(e.kind, ErrorKind::SessionExpired | ErrorKind::PremiumRequired))
                {
                    self.st.error = None;
                    self.st.status = Status::Paused;
                }
            }
            Command::Shutdown => unreachable!(),
        }
        self.dirty = true;
    }

    fn resume(&mut self) {
        if self.loaded {
            self.engine.play();
        } else if self.queue.current.is_some() {
            let pos = if self.st.status == Status::Ended { 0.0 } else { self.st.position };
            self.start_current(pos, true);
        }
    }

    fn seek(&mut self, secs: f64) {
        let secs = secs.max(0.0);
        self.st.position = secs;
        self.st.sample_ms = sample_ms();
        if let Some(t) = self.tracker.as_mut() {
            t.seeked(secs);
        }
        if self.loaded {
            self.engine.seek(secs);
        }
    }

    fn next(&mut self, auto: bool) {
        if self.queue.advance(auto).is_some() {
            self.start_current(0.0, true);
        } else if self.queue.source.has_more() {
            self.continue_after_more = true;
            self.fetch_more();
        } else if auto {
            self.close_tracker();
            self.loaded = false;
            self.st.status = Status::Ended;
        }
    }

    fn stop_all(&mut self) {
        self.close_tracker();
        self.engine.stop();
        self.loaded = false;
        self.generation += 1;
        self.st = PlayerState {
            volume: self.st.volume,
            repeat: self.queue.repeat,
            ..Default::default()
        };
    }

    fn set_loading_placeholder(&mut self) {
        self.close_tracker();
        self.engine.stop();
        self.loaded = false;
        self.generation += 1;
        self.st.status = Status::Loading;
        self.st.error = None;
    }

    fn sync_track_from_queue(&mut self) {
        self.st.track = self.queue.current_track().cloned();
        self.st.index = self.queue.current;
    }

    /// Load the queue's current track, starting at `start` seconds.
    fn start_current(&mut self, start: f64, autoplay: bool) {
        self.close_tracker();
        self.generation += 1;
        self.loaded = false;
        self.prefetched = None;
        self.sync_track_from_queue();
        let Some(track) = self.st.track.clone() else {
            self.stop_all();
            return;
        };
        self.engine.stop();
        self.st.status = Status::Loading;
        self.st.position = start;
        self.st.duration = track.duration_secs.map(f64::from);
        self.st.stream = None;
        self.st.error = None;
        let generation = self.generation;
        let resolver = self.resolver.clone();
        let tx = self.itx.clone();
        tokio::spawn(async move {
            let result = resolver.resolve(&track.video_id).await;
            let _ = tx.send(Internal::Resolved {
                generation,
                result,
                start,
                autoplay,
            });
        });
    }

    // ---- async results ----------------------------------------------------------------

    fn internal(&mut self, i: Internal) {
        match i {
            Internal::Resolved {
                generation,
                result,
                start,
                autoplay,
            } => {
                if generation != self.generation {
                    return;
                }
                match result {
                    Ok(stream) => {
                        self.net_retries = 0;
                        self.st.stream = Some(StreamInfo {
                            itag: stream.itag,
                            mime: stream.mime.clone(),
                            bitrate_kbps: stream.bitrate / 1000,
                            loudness_db: stream.loudness_db,
                        });
                        if let Some(d) = stream.duration_secs {
                            self.st.duration = Some(f64::from(d));
                        }
                        self.tracker = stream
                            .tracking
                            .clone()
                            .filter(|_| self.config.report_plays)
                            .map(|t| Tracker::new(t, start, self.api.epoch()));
                        self.engine.load(&stream.url, start, autoplay, generation);
                        self.loaded = true;
                        if !autoplay {
                            self.st.status = Status::Paused;
                        }
                    }
                    Err(e) => self.load_failed(e),
                }
            }
            Internal::Watch { result } => match result {
                Ok((tracks, start, source)) if !tracks.is_empty() => {
                    self.queue.replace(tracks, start, source);
                    self.start_current(0.0, true);
                }
                Ok(_) => self.fail(Error::Unplayable("nothing to play".into())),
                Err(e) => self.fail(e),
            },
            Internal::More { result } => {
                self.fetching_more = false;
                match result {
                    Ok((tracks, source)) => {
                        self.queue.extend_from_source(tracks, source);
                        if std::mem::take(&mut self.continue_after_more) {
                            self.next(false);
                        }
                    }
                    Err(e) => {
                        tracing::warn!("could not extend the queue: {e}");
                        if std::mem::take(&mut self.continue_after_more) {
                            self.st.status = Status::Ended;
                        }
                    }
                }
            }
            Internal::Retry { generation } => {
                if generation == self.generation && self.st.status == Status::Error {
                    self.start_current(self.st.position, true);
                }
            }
        }
    }

    fn load_failed(&mut self, e: Error) {
        tracing::warn!(kind = ?e.kind(), "could not load track: {e}");
        match e.kind() {
            ErrorKind::Network => {
                // Offline or flaky: keep trying with backoff, stay on this track.
                self.net_retries += 1;
                let delay = Duration::from_secs((1u64 << (self.net_retries - 1).min(5)).min(30));
                self.fail(e);
                let generation = self.generation;
                let tx = self.itx.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(delay).await;
                    let _ = tx.send(Internal::Retry { generation });
                });
            }
            ErrorKind::Unplayable | ErrorKind::Protocol | ErrorKind::Other => {
                self.skip_streak += 1;
                if self.skip_streak < self.config.max_skip_streak && self.queue.peek_next(false).is_some() {
                    let msg = e.to_string();
                    self.next(false);
                    self.st.error = Some(PlayerError {
                        kind: e.kind(),
                        message: msg,
                    });
                } else {
                    self.fail(e);
                }
            }
            _ => self.fail(e),
        }
    }

    fn fail(&mut self, e: Error) {
        self.loaded = false;
        self.st.status = Status::Error;
        self.st.error = Some(PlayerError {
            kind: e.kind(),
            message: e.to_string(),
        });
    }

    // ---- engine -------------------------------------------------------------------------

    fn engine_event(&mut self, e: EngineEvent) {
        if e.token != self.generation || !self.loaded {
            return;
        }
        if matches!(
            &e.kind,
            EngineEventKind::Playing | EngineEventKind::Paused | EngineEventKind::Buffering(_)
        ) {
            self.measure_position();
        }
        match e.kind {
            EngineEventKind::Playing => {
                self.st.status = Status::Playing;
                self.st.error = None;
                self.skip_streak = 0;
                self.stream_retries = 0;
                if let Some(t) = self.tracker.as_mut() {
                    t.begin(&self.api);
                }
            }
            EngineEventKind::Paused => self.st.status = Status::Paused,
            EngineEventKind::Buffering(p) => {
                if p < 100 && self.st.status == Status::Playing {
                    self.st.status = Status::Buffering;
                }
            }
            EngineEventKind::Duration(d) => self.st.duration = Some(d),
            EngineEventKind::Ended => {
                if let Some(d) = self.st.duration {
                    self.st.position = d;
                }
                self.close_tracker();
                self.next(true);
            }
            EngineEventKind::Error(msg) => {
                // Usually an expired URL or a dropped connection: fetch a fresh URL
                // and continue where it stopped, a few times, before giving up.
                tracing::warn!("engine error: {msg}");
                if let Some(t) = &self.st.track {
                    self.resolver.invalidate(&t.video_id);
                }
                if let Some(p) = self.engine.position() {
                    self.st.position = p;
                }
                self.stream_retries += 1;
                if self.stream_retries <= 3 {
                    self.start_current(self.st.position, true);
                } else {
                    self.load_failed(Error::Network(format!("playback failed: {msg}")));
                }
            }
        }
    }

    // ---- periodic ------------------------------------------------------------------------

    fn measure_position(&mut self) {
        if let Some(position) = self.engine.position() {
            self.st.position = position;
            self.st.sample_ms = sample_ms();
        }
    }

    fn tick(&mut self) {
        if self.loaded && matches!(self.st.status, Status::Playing | Status::Buffering) {
            self.measure_position();
            if let Some(t) = self.tracker.as_mut() {
                t.tick(&self.api, self.st.position);
            }
            self.prefetch_next();
        }
        if self.queue.wants_more() && !self.fetching_more {
            self.fetch_more();
        }
        if self.dirty && self.last_save.elapsed() >= self.config.save_every {
            self.persist();
        }
    }

    /// Resolve the next track ahead of time so it starts instantly.
    fn prefetch_next(&mut self) {
        let near_end = self.st.duration.is_some_and(|d| d - self.st.position < 45.0) || self.st.position > 20.0;
        if !near_end {
            return;
        }
        let Some(next) = self.queue.peek_next(true).and_then(|i| self.queue.tracks.get(i)) else {
            return;
        };
        if self.prefetched.as_deref() == Some(next.video_id.as_str()) {
            return;
        }
        self.prefetched = Some(next.video_id.clone());
        let id = next.video_id.clone();
        let resolver = self.resolver.clone();
        tokio::spawn(async move {
            if let Err(e) = resolver.resolve(&id).await {
                tracing::debug!("prefetch failed: {e}");
            }
        });
    }

    fn fetch_more(&mut self) {
        if self.fetching_more {
            return;
        }
        self.fetching_more = true;
        let source = self.queue.source.clone();
        let api = self.api.clone();
        let tx = self.itx.clone();
        tokio::spawn(async move {
            let result = fetch_more(&api, &source).await;
            let _ = tx.send(Internal::More { result });
        });
    }

    fn close_tracker(&mut self) {
        if let Some(t) = self.tracker.take() {
            t.finish(&self.api, self.st.position);
        }
    }

    fn publish(&mut self) {
        self.st.repeat = self.queue.repeat;
        self.state_tx.send_if_modified(|s| {
            if *s != self.st {
                self.st.sequence = s.sequence.wrapping_add(1);
                *s = self.st.clone();
                true
            } else {
                false
            }
        });
        if self.queue_tx.borrow().version != self.queue.version {
            self.queue_tx.send_replace(Arc::new(self.queue.clone()));
        }
    }

    fn persist(&mut self) {
        (self.save)(&Saved {
            queue: self.queue.clone(),
            position: self.st.position,
            volume: Some(self.st.volume),
        });
        self.dirty = false;
        self.last_save = Instant::now();
    }
}

async fn fetch_watch(api: &Api, t: &WatchTarget) -> Result<(Vec<Track>, usize, Source), Error> {
    // A bare song starts its radio, as the website does; without a playlist `next` returns one item.
    let radio = match (&t.video_id, &t.playlist_id) {
        (Some(v), None) => Some(format!("RDAMVM{v}")),
        _ => None,
    };
    let playlist = t.playlist_id.as_deref().or(radio.as_deref());
    let params = t.params.as_deref().or(radio.as_ref().map(|_| "wAEB"));
    let v = api.next(t.video_id.as_deref(), playlist, params).await?;
    let page = parse::page(&v);
    let section = page.sections.iter().find(|s| s.items.iter().any(|i| i.video_id.is_some()));
    let tracks: Vec<Track> = section.map(|s| s.items.iter().filter_map(Track::from_item).collect()).unwrap_or_default();
    let start = t
        .video_id
        .as_ref()
        .and_then(|v| tracks.iter().position(|tr| &tr.video_id == v))
        .unwrap_or(0);
    let source = Source {
        continuation: section.and_then(|s| s.continuation.clone()),
        automix: page.automix.clone(),
    };
    Ok((tracks, start, source))
}

async fn fetch_more(api: &Api, source: &Source) -> Result<(Vec<Track>, Source), Error> {
    if let Some(tok) = &source.continuation {
        let v = api.next_continuation(tok).await?;
        let page = parse::page(&v);
        let s = page.sections.first();
        let tracks = s.map(|s| s.items.iter().filter_map(Track::from_item).collect()).unwrap_or_default();
        // Keep the automix fallback for when the continuation runs dry.
        let next = Source {
            continuation: s.and_then(|s| s.continuation.clone()),
            automix: source.automix.clone(),
        };
        return Ok((tracks, next));
    }
    if let Some(target) = &source.automix {
        let (tracks, _, next) = fetch_watch(api, target).await?;
        return Ok((tracks, next));
    }
    Ok((vec![], Source::default()))
}

/// Listening reports for one play, on the web player's schedule.
struct Tracker {
    tracking: Tracking,
    cpn: String,
    epoch: u64,
    started: Option<Instant>,
    from: f64,
    at: f64,
    flush_index: usize,
    due: u64,
}

impl Tracker {
    fn new(tracking: Tracking, start: f64, epoch: u64) -> Tracker {
        let due = tracking.flush_at.first().copied().unwrap_or(tracking.flush_every);
        Tracker {
            tracking,
            cpn: cpn(),
            epoch,
            started: None,
            from: start,
            at: start,
            flush_index: 0,
            due,
        }
    }

    /// Playback actually started: report the play (puts it in history).
    fn begin(&mut self, api: &Api) {
        if self.started.is_some() {
            return;
        }
        self.started = Some(Instant::now());
        let (api, url, cpn) = (api.clone(), self.tracking.playback_url.clone(), self.cpn.clone());
        let epoch = self.epoch;
        tokio::spawn(async move {
            if api.epoch() != epoch {
                return;
            }
            match api.get_signed(&url, &[("ver", "2"), ("c", "WEB_REMIX"), ("cpn", &cpn)]).await {
                Ok(()) => tracing::debug!("reported play"),
                Err(e) => tracing::info!("could not report play: {e}"),
            }
        });
    }

    fn seeked(&mut self, to: f64) {
        self.from = to;
        self.at = to;
    }

    fn tick(&mut self, api: &Api, pos: f64) {
        let Some(started) = self.started else { return };
        if pos < self.at || pos > self.at + 5.0 {
            self.from = pos; // a jump starts a new stretch
        }
        self.at = pos;
        if started.elapsed().as_secs() >= self.due {
            self.report(api, false);
            self.flush_index += 1;
            self.due = self
                .tracking
                .flush_at
                .get(self.flush_index)
                .copied()
                .unwrap_or(self.due + self.tracking.flush_every);
        }
    }

    fn finish(mut self, api: &Api, pos: f64) {
        if self.started.is_some() {
            if pos >= self.at {
                self.at = pos;
            }
            self.report(api, true);
        }
    }

    fn report(&mut self, api: &Api, last: bool) {
        let Some(url) = self.tracking.watchtime_url.clone() else { return };
        let Some(started) = self.started else { return };
        if self.at <= self.from && !last {
            return;
        }
        let (st, et, rt) = (
            format!("{:.3}", self.from),
            format!("{:.3}", self.at),
            format!("{:.3}", started.elapsed().as_secs_f64()),
        );
        self.from = self.at;
        let (api, cpn, epoch) = (api.clone(), self.cpn.clone(), self.epoch);
        tokio::spawn(async move {
            if api.epoch() != epoch {
                return;
            }
            let mut q = vec![
                ("ver", "2"),
                ("c", "WEB_REMIX"),
                ("cpn", cpn.as_str()),
                ("cmt", et.as_str()),
                ("st", st.as_str()),
                ("et", et.as_str()),
                ("rt", rt.as_str()),
                ("state", if last { "paused" } else { "playing" }),
            ];
            if last {
                q.push(("final", "1"));
            }
            if let Err(e) = api.get_signed(&url, &q).await {
                tracing::debug!("watchtime report failed: {e}");
            }
        });
    }
}

/// Client playback nonce: 16 chars of the web player's alphabet.
fn cpn() -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut rng = fastrand::Rng::new();
    (0..16).map(|_| ALPHABET[rng.usize(..64)] as char).collect()
}

fn sample_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
