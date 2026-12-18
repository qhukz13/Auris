//! Video id → playable audio URL, the way music.youtube.com's own player gets it:
//! the signed-in WEB_REMIX `/player` response, whose stream URLs need the `sig` and
//! `n` challenges solved. Premium accounts need no PO token on this path (verified
//! 2026-12-12, see RESEARCH.md); other accounts are cut off after ~1 MiB, so they get
//! [`Error::PremiumRequired`] up front instead of a stream that stops.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::innertube::{Api, SiteConfig, USER_AGENT, now};
use crate::session::ORIGIN;
use crate::solver::{self, Request, Solver};
use crate::store::{Paths, load_json, save_json};

/// Preference order: Opus ~256k (Premium), Opus ~160k, AAC 256k (Premium), AAC 128k.
const ITAG_PREFERENCE: &[u64] = &[774, 251, 141, 140];
const COLD_TIMEOUT: Duration = Duration::from_secs(90);
const SOLVE_TIMEOUT: Duration = Duration::from_secs(20);
/// Don't hand out URLs this close to expiry.
const EXPIRY_MARGIN: u64 = 10 * 60;
const URL_CACHE_MAX: usize = 64;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Stream {
    pub video_id: String,
    pub url: String,
    pub itag: u64,
    pub mime: String,
    pub bitrate: u64,
    pub content_length: Option<u64>,
    pub duration_secs: Option<u32>,
    /// Loudness relative to YouTube's target, for normalization.
    pub loudness_db: Option<f64>,
    pub expires_at: u64,
    pub tracking: Option<Tracking>,
}

/// Where the web player reports listening (history, recommendations).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tracking {
    pub playback_url: String,
    pub watchtime_url: Option<String>,
    pub flush_at: Vec<u64>,
    pub flush_every: u64,
}

/// What the player needs from a resolver (a trait so tests can fake it).
pub trait StreamSource: Send + Sync + 'static {
    fn resolve(&self, video_id: &str) -> impl std::future::Future<Output = Result<Stream>> + Send;
    fn invalidate(&self, video_id: &str);
}

impl StreamSource for Resolver {
    fn resolve(&self, video_id: &str) -> impl std::future::Future<Output = Result<Stream>> + Send {
        async move {
            if let Some(local) = self.downloads.local(&self.api, video_id) {
                return Ok(local);
            }
            Resolver::resolve(self, video_id).await
        }
    }
    fn invalidate(&self, video_id: &str) {
        Resolver::invalidate(self, video_id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PlayerScript {
    id: String,
    sts: u64,
}

pub struct Resolver {
    pub downloads: crate::downloads::Downloads,
    api: Api,
    solver: Solver,
    dir: PathBuf,
    player: tokio::sync::Mutex<Option<PlayerScript>>,
    urls: Mutex<HashMap<String, Stream>>,
}

impl Resolver {
    pub fn new(api: Api, solver: Solver, paths: &Paths) -> Resolver {
        let dir = paths.cache.join("player");
        let current: Option<PlayerScript> = load_json(&dir.join("current.json"));
        Resolver {
            downloads: crate::downloads::Downloads::new(&paths.data),
            api,
            solver,
            dir,
            player: tokio::sync::Mutex::new(current),
            urls: Mutex::new(HashMap::new()),
        }
    }

    /// A stream for `video_id`, from cache when still fresh.
    pub async fn resolve(&self, video_id: &str) -> Result<Stream> {
        if let Some(s) = self.cached(video_id) {
            return Ok(s);
        }
        let s = match self.resolve_fresh(video_id).await {
            Err(Error::Protocol(e)) => {
                // Possibly a stale cached player: start over once from a fresh config.
                tracing::warn!(video_id, "resolve failed ({e}); retrying with a fresh player");
                self.forget_player().await;
                self.api.refresh_config().await?;
                self.resolve_fresh(video_id).await?
            }
            r => r?,
        };
        let mut urls = self.urls.lock().unwrap();
        if urls.len() >= URL_CACHE_MAX {
            let t = now();
            urls.retain(|_, s| s.expires_at > t + EXPIRY_MARGIN);
        }
        urls.insert(video_id.to_owned(), s.clone());
        Ok(s)
    }

    pub fn cached(&self, video_id: &str) -> Option<Stream> {
        let urls = self.urls.lock().unwrap();
        urls.get(video_id).filter(|s| s.expires_at > now() + EXPIRY_MARGIN).cloned()
    }

    /// Drop a cached URL (it failed mid-stream).
    pub fn invalidate(&self, video_id: &str) {
        self.urls.lock().unwrap().remove(video_id);
    }

    /// Get the current player ready ahead of the first play (the cold preprocessing
    /// takes ~15 s when YouTube has shipped a new player).
    pub async fn warm_up(&self) -> Result<()> {
        let cfg = self.api.config().await?;
        self.ensure_player(&cfg).await.map(drop)
    }

    async fn resolve_fresh(&self, video_id: &str) -> Result<Stream> {
        if !self.api.is_signed_in() {
            return Err(Error::SessionExpired);
        }
        let cfg = self.api.config().await?;
        if cfg.premium == Some(false) {
            return Err(Error::PremiumRequired);
        }
        let player = self.ensure_player(&cfg).await?;
        let resp = self.api.player(video_id, Some(player.sts)).await?;
        check_playability(&resp)?;
        let fmt = pick_format(&resp).ok_or_else(|| Error::Unplayable("no audio stream offered".into()))?;
        let url = self.solve_url(&player, fmt).await?;
        let expires_at = url::Url::parse(&url)
            .ok()
            .and_then(|u| u.query_pairs().find(|(k, _)| k == "expire").and_then(|(_, v)| v.parse().ok()))
            .unwrap_or_else(|| now() + 3600);
        Ok(Stream {
            video_id: video_id.to_owned(),
            url,
            itag: fmt["itag"].as_u64().unwrap_or(0),
            mime: fmt["mimeType"].as_str().unwrap_or("").to_owned(),
            bitrate: fmt["bitrate"].as_u64().unwrap_or(0),
            content_length: fmt["contentLength"].as_str().and_then(|s| s.parse().ok()),
            duration_secs: resp["videoDetails"]["lengthSeconds"].as_str().and_then(|s| s.parse().ok()),
            loudness_db: resp["playerConfig"]["audioConfig"]["loudnessDb"].as_f64(),
            expires_at,
            tracking: tracking(&resp),
        })
    }

    async fn solve_url(&self, player: &PlayerScript, fmt: &Value) -> Result<String> {
        let (base, sig, sig_param) = if let Some(u) = fmt["url"].as_str() {
            (u.to_owned(), None, String::new())
        } else {
            let sc: HashMap<String, String> = url::form_urlencoded::parse(fmt["signatureCipher"].as_str().unwrap_or("").as_bytes())
                .into_owned()
                .collect();
            let base = sc.get("url").cloned().ok_or_else(|| Error::Protocol("format without url".into()))?;
            (base, sc.get("s").cloned(), sc.get("sp").cloned().unwrap_or_else(|| "signature".into()))
        };
        let mut u = url::Url::parse(&base).map_err(|e| Error::Protocol(format!("stream url: {e}")))?;
        let n = u.query_pairs().find(|(k, _)| k == "n").map(|(_, v)| v.into_owned());
        if n.is_none() && sig.is_none() {
            return Ok(base);
        }
        let (_, pre) = solver::player_cache_paths(&self.dir, &player.id);
        let req = Request {
            player: pre,
            preprocessed: true,
            save_preprocessed: None,
            n: n.iter().cloned().collect(),
            sig: sig.iter().cloned().collect(),
        };
        let t = Instant::now();
        let out = self.solver.solve(&req, SOLVE_TIMEOUT).await?;
        tracing::debug!("solved challenges in {:?}", t.elapsed());
        let mut pairs: Vec<(String, String)> = u.query_pairs().into_owned().filter(|(k, _)| k != "n").collect();
        if let Some(n) = n {
            let solved = out.n.get(&n).ok_or_else(|| Error::Protocol("n challenge unsolved".into()))?;
            pairs.push(("n".into(), solved.clone()));
        }
        if let Some(s) = sig {
            let solved = out.sig.get(&s).ok_or_else(|| Error::Protocol("sig challenge unsolved".into()))?;
            pairs.push((sig_param, solved.clone()));
        }
        u.query_pairs_mut().clear().extend_pairs(pairs);
        Ok(u.into())
    }

    /// The preprocessed player for the site's current player version, building it if
    /// needed.
    async fn ensure_player(&self, cfg: &SiteConfig) -> Result<PlayerScript> {
        let id = cfg
            .player_id()
            .ok_or_else(|| Error::Protocol("no player script in site config".into()))?
            .to_owned();
        let mut guard = self.player.lock().await;
        let (raw, pre) = solver::player_cache_paths(&self.dir, &id);
        if let Some(p) = guard.as_ref().filter(|p| p.id == id && pre.exists()) {
            return Ok(p.clone());
        }
        std::fs::create_dir_all(&self.dir)?;
        let js_url = format!("{ORIGIN}{}", cfg.js_url.as_deref().unwrap_or_default());
        tracing::info!(player = %id, "new player script; preparing challenge solver");
        let t = Instant::now();
        let js = self
            .api
            .http()
            .get(&js_url)
            .header("User-Agent", USER_AGENT)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        let sts = solver::signature_timestamp(&js).ok_or_else(|| Error::Protocol("signatureTimestamp not found in player".into()))?;
        crate::store::write_atomic(&raw, js.as_bytes(), 0o600)?;
        drop(js);
        let req = Request {
            player: raw.clone(),
            preprocessed: false,
            save_preprocessed: Some(pre.clone()),
            n: vec![],
            sig: vec![],
        };
        let r = self.solver.solve(&req, COLD_TIMEOUT).await;
        let _ = std::fs::remove_file(&raw);
        r?;
        if !pre.exists() {
            return Err(Error::Protocol("solver did not produce a preprocessed player".into()));
        }
        tracing::info!(player = %id, "solver ready in {:?}", t.elapsed());
        let p = PlayerScript { id: id.clone(), sts };
        save_json(&self.dir.join("current.json"), &p)?;
        // Old players are useless now.
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.ends_with(".js") && !name.starts_with(&id) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        *guard = Some(p.clone());
        Ok(p)
    }

    async fn forget_player(&self) {
        let mut guard = self.player.lock().await;
        if let Some(p) = guard.take() {
            let (_, pre) = solver::player_cache_paths(&self.dir, &p.id);
            let _ = std::fs::remove_file(pre);
        }
    }
}

fn check_playability(resp: &Value) -> Result<()> {
    let ps = &resp["playabilityStatus"];
    match ps["status"].as_str() {
        Some("OK") => Ok(()),
        Some("LOGIN_REQUIRED") if ps["reason"].as_str().is_some_and(|r| r.to_lowercase().contains("bot")) => {
            Err(Error::Protocol("YouTube asked to confirm this is not a bot".into()))
        }
        Some("LOGIN_REQUIRED") => Err(Error::SessionExpired),
        Some(other) => {
            let reason = ps["reason"].as_str().or_else(|| ps["messages"][0].as_str()).unwrap_or(other);
            Err(Error::Unplayable(reason.to_owned()))
        }
        None => Err(Error::Protocol("player response without playability status".into())),
    }
}

fn pick_format(resp: &Value) -> Option<&Value> {
    let fmts = resp["streamingData"]["adaptiveFormats"].as_array()?;
    let audio: Vec<&Value> = fmts
        .iter()
        .filter(|f| f["mimeType"].as_str().is_some_and(|m| m.starts_with("audio/")))
        .collect();
    for want in ITAG_PREFERENCE {
        if let Some(f) = audio.iter().find(|f| f["itag"].as_u64() == Some(*want)) {
            return Some(f);
        }
    }
    audio.into_iter().max_by_key(|f| f["bitrate"].as_u64().unwrap_or(0))
}

fn tracking(resp: &Value) -> Option<Tracking> {
    let t = &resp["playbackTracking"];
    Some(Tracking {
        playback_url: t["videostatsPlaybackUrl"]["baseUrl"].as_str()?.to_owned(),
        watchtime_url: t["videostatsWatchtimeUrl"]["baseUrl"].as_str().map(str::to_owned),
        flush_at: t["videostatsScheduledFlushWalltimeSeconds"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_u64).collect())
            .unwrap_or_else(|| vec![10, 20, 30]),
        flush_every: t["videostatsDefaultFlushIntervalSeconds"].as_u64().filter(|s| *s > 0).unwrap_or(40),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn prefers_premium_opus() {
        let resp = json!({"streamingData": {"adaptiveFormats": [
            {"itag": 140, "mimeType": "audio/mp4", "bitrate": 130000},
            {"itag": 774, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 283000},
            {"itag": 251, "mimeType": "audio/webm", "bitrate": 146000},
            {"itag": 137, "mimeType": "video/mp4", "bitrate": 4000000}]}});
        assert_eq!(pick_format(&resp).unwrap()["itag"], 774);
        let resp = json!({"streamingData": {"adaptiveFormats": [
            {"itag": 999, "mimeType": "audio/x", "bitrate": 1}, {"itag": 998, "mimeType": "audio/y", "bitrate": 9}]}});
        assert_eq!(pick_format(&resp).unwrap()["itag"], 998);
    }

    #[test]
    fn playability_errors() {
        assert!(check_playability(&json!({"playabilityStatus": {"status": "OK"}})).is_ok());
        assert!(matches!(
            check_playability(&json!({"playabilityStatus": {"status": "LOGIN_REQUIRED"}})),
            Err(Error::SessionExpired)
        ));
        assert!(matches!(
            check_playability(&json!({"playabilityStatus": {"status": "UNPLAYABLE", "reason": "Not available in your country"}})),
            Err(Error::Unplayable(r)) if r.contains("country")
        ));
    }
}
