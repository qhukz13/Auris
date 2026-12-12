//! [`AudioEngine`] on GStreamer: one audio-only `playbin` (`souphttpsrc` → demux →
//! decoder → `pulsesink`/`autoaudiosink`). GStreamer is already on any system that has
//! WebKitGTK, so this adds nothing to the download.
//!
//! The bus is drained on a dedicated thread (no GLib main loop needed). Events are
//! tagged with the token of the `load` they belong to; bus messages left over from a
//! previous stream are flushed on each load.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use auris_core::innertube::USER_AGENT;
use auris_core::player::{AudioEngine, EngineEvent, EngineEventKind};
use gstreamer as gst;
use gstreamer::prelude::*;
use tokio::sync::mpsc::UnboundedSender;

#[derive(Default)]
struct Pending {
    /// Seek to apply once the new stream has prerolled.
    seek: Option<f64>,
    /// Go to PLAYING after preroll (and after buffering completes).
    want_playing: bool,
    /// Paused by us for network buffering, not by the user.
    buffering: bool,
}

pub struct GstEngine {
    playbin: gst::Element,
    token: Arc<AtomicU64>,
    pending: Arc<Mutex<Pending>>,
    _bus_thread: std::thread::JoinHandle<()>,
}

impl GstEngine {
    pub fn new(events: UnboundedSender<EngineEvent>) -> Result<GstEngine, String> {
        gst::init().map_err(|e| format!("GStreamer init: {e}"))?;
        let playbin = gst::ElementFactory::make("playbin").name("auris").build().map_err(|e| format!("playbin: {e}"))?;
        // Audio only, software volume: no video decoding, no subtitles.
        playbin.set_property_from_str("flags", "audio+soft-volume+buffering");
        if let Ok(sink) = gst::ElementFactory::make("pulsesink").build() {
            if sink.has_property("client-name") {
                sink.set_property("client-name", "Auris");
            }
            playbin.set_property("audio-sink", &sink);
        }
        playbin.connect("source-setup", false, |args| {
            if let Some(src) = args.get(1).and_then(|v| v.get::<gst::Element>().ok()) {
                if src.has_property("user-agent") {
                    src.set_property("user-agent", USER_AGENT);
                }
                if src.has_property("retries") {
                    src.set_property("retries", 5i32);
                }
                if src.has_property("timeout") {
                    src.set_property("timeout", 15u32);
                }
            }
            None
        });
        let token = Arc::new(AtomicU64::new(0));
        let pending = Arc::new(Mutex::new(Pending::default()));
        let bus = playbin.bus().ok_or("playbin has no bus")?;
        let thread = {
            let (playbin, token, pending) = (playbin.clone(), token.clone(), pending.clone());
            std::thread::Builder::new()
                .name("auris-gst-bus".into())
                .spawn(move || bus_loop(bus, playbin, token, pending, events))
                .map_err(|e| e.to_string())?
        };
        Ok(GstEngine { playbin, token, pending, _bus_thread: thread })
    }

    fn set_state(&self, s: gst::State) {
        if let Err(e) = self.playbin.set_state(s) {
            tracing::warn!("set_state {s:?}: {e}");
        }
    }
}

impl AudioEngine for GstEngine {
    fn load(&mut self, url: &str, start_secs: f64, autoplay: bool, token: u64) {
        self.set_state(gst::State::Null);
        if let Some(bus) = self.playbin.bus() {
            bus.set_flushing(true);
            bus.set_flushing(false);
        }
        self.token.store(token, Ordering::SeqCst);
        *self.pending.lock().unwrap() = Pending { seek: (start_secs > 0.5).then_some(start_secs), want_playing: autoplay, buffering: false };
        self.playbin.set_property("uri", url);
        // Preroll first; the bus thread seeks and starts playback at ASYNC_DONE.
        self.set_state(gst::State::Paused);
    }

    fn play(&mut self) {
        let mut p = self.pending.lock().unwrap();
        p.want_playing = true;
        if !p.buffering {
            drop(p);
            self.set_state(gst::State::Playing);
        }
    }

    fn pause(&mut self) {
        self.pending.lock().unwrap().want_playing = false;
        self.set_state(gst::State::Paused);
    }

    fn stop(&mut self) {
        self.pending.lock().unwrap().want_playing = false;
        self.token.store(u64::MAX, Ordering::SeqCst);
        self.set_state(gst::State::Null);
    }

    fn seek(&mut self, secs: f64) {
        let pos = gst::ClockTime::from_nseconds((secs.max(0.0) * 1e9) as u64);
        if self.playbin.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, pos).is_err() {
            // Not prerolled yet: apply after preroll.
            self.pending.lock().unwrap().seek = Some(secs);
        }
    }

    fn set_volume(&mut self, volume: f64) {
        // Perceptual (cubic) → linear amplitude, as volume sliders usually map.
        self.playbin.set_property("volume", volume.clamp(0.0, 1.0).powi(3));
    }

    fn position(&self) -> Option<f64> {
        self.playbin.query_position::<gst::ClockTime>().map(|t| t.nseconds() as f64 / 1e9)
    }
}

impl Drop for GstEngine {
    fn drop(&mut self) {
        let _ = self.playbin.set_state(gst::State::Null);
        if let Some(bus) = self.playbin.bus() {
            // Wakes the bus thread so it can exit.
            let _ = bus.post(gst::message::Application::new(gst::Structure::new_empty("auris-quit")));
        }
    }
}

fn bus_loop(bus: gst::Bus, playbin: gst::Element, token: Arc<AtomicU64>, pending: Arc<Mutex<Pending>>, events: UnboundedSender<EngineEvent>) {
    use gst::MessageView as M;
    let emit = |kind: EngineEventKind| {
        let t = token.load(Ordering::SeqCst);
        if t != u64::MAX {
            let _ = events.send(EngineEvent { token: t, kind });
        }
    };
    for msg in bus.iter_timed(gst::ClockTime::NONE) {
        let from_playbin = msg.src().is_some_and(|s| s == playbin.upcast_ref::<gst::Object>());
        match msg.view() {
            M::Application(a) if a.structure().is_some_and(|s| s.name() == "auris-quit") => break,
            M::Eos(_) => emit(EngineEventKind::Ended),
            M::Error(e) => {
                // Only the message: the debug string can contain the stream URL.
                tracing::warn!(source = ?e.src().map(|s| s.name()), "gstreamer error: {}", e.error());
                emit(EngineEventKind::Error(e.error().to_string()));
            }
            M::Buffering(b) => {
                let percent = b.percent().clamp(0, 100) as u8;
                let mut p = pending.lock().unwrap();
                if percent < 100 && !p.buffering && p.want_playing {
                    p.buffering = true;
                    drop(p);
                    let _ = playbin.set_state(gst::State::Paused);
                    emit(EngineEventKind::Buffering(percent));
                } else if percent >= 100 && p.buffering {
                    p.buffering = false;
                    let play = p.want_playing;
                    drop(p);
                    if play {
                        let _ = playbin.set_state(gst::State::Playing);
                    }
                    emit(EngineEventKind::Buffering(100));
                }
            }
            M::AsyncDone(_) => {
                let mut p = pending.lock().unwrap();
                if let Some(s) = p.seek.take() {
                    drop(p);
                    let pos = gst::ClockTime::from_nseconds((s * 1e9) as u64);
                    // The seek prerolls again and yields another ASYNC_DONE.
                    if playbin.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, pos).is_ok() {
                        continue;
                    }
                    p = pending.lock().unwrap();
                }
                let play = p.want_playing && !p.buffering;
                drop(p);
                if let Some(d) = playbin.query_duration::<gst::ClockTime>() {
                    emit(EngineEventKind::Duration(d.nseconds() as f64 / 1e9));
                }
                if play && playbin.current_state() != gst::State::Playing {
                    let _ = playbin.set_state(gst::State::Playing);
                }
            }
            M::DurationChanged(_) => {
                if let Some(d) = playbin.query_duration::<gst::ClockTime>() {
                    emit(EngineEventKind::Duration(d.nseconds() as f64 / 1e9));
                }
            }
            M::StateChanged(s) if from_playbin => match s.current() {
                gst::State::Playing => emit(EngineEventKind::Playing),
                gst::State::Paused if s.old() == gst::State::Playing && !pending.lock().unwrap().buffering => emit(EngineEventKind::Paused),
                gst::State::Paused if s.old() == gst::State::Ready && !pending.lock().unwrap().want_playing => emit(EngineEventKind::Paused),
                _ => {}
            },
            _ => {}
        }
    }
}
