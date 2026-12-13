//! Transport for music.youtube.com's internal API (`/youtubei/v1/*`), as the
//! WEB_REMIX web client speaks it. Response parsing lives in `parse.rs`.

use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::error::{Error, Result};
use crate::model::LikeStatus;
use crate::session::{ORIGIN, Session};
use crate::store::{Paths, load_json, save_json};

pub const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";
const CLIENT_NAME: &str = "WEB_REMIX";
const CLIENT_NAME_ID: &str = "67";
const CONFIG_TTL: Duration = Duration::from_secs(6 * 3600);
const RETRIES: u32 = 2;

/// What the web app's page tells its own client (`ytcfg`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SiteConfig {
    pub client_version: String,
    pub visitor_data: String,
    /// Path of the current player script (`/s/player/<id>/.../base.js`).
    pub js_url: Option<String>,
    pub hl: String,
    pub gl: String,
    pub logged_in: bool,
    pub premium: Option<bool>,
    /// Unix seconds.
    pub fetched_at: u64,
}

impl SiteConfig {
    pub fn parse(page: &str) -> Option<SiteConfig> {
        Some(SiteConfig {
            client_version: json_str(page, "INNERTUBE_CLIENT_VERSION")?,
            visitor_data: json_str(page, "VISITOR_DATA")?,
            js_url: json_str(page, "jsUrl").or_else(|| json_str(page, "PLAYER_JS_URL")),
            hl: json_str(page, "HL").unwrap_or_else(|| "en".into()),
            gl: json_str(page, "GL").unwrap_or_else(|| "US".into()),
            logged_in: json_raw(page, "LOGGED_IN") == Some("true"),
            premium: json_raw(page, "IS_SUBSCRIBER").map(|v| v == "true"),
            fetched_at: now(),
        })
    }

    pub fn player_id(&self) -> Option<&str> {
        // /s/player/b6fad11a/player_es6.vflset/en_US/base.js
        self.js_url.as_deref()?.strip_prefix("/s/player/")?.split('/').next()
    }

    fn is_fresh(&self) -> bool {
        now().saturating_sub(self.fetched_at) < CONFIG_TTL.as_secs()
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The value of the first `"key":"..."` in `hay`, JSON-unescaped.
pub fn json_str(hay: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\":\"");
    let start = hay.find(&pat)? + pat.len();
    let rest = &hay[start..];
    let mut end = None;
    let mut escaped = false;
    for (i, c) in rest.char_indices() {
        match (escaped, c) {
            (true, _) => escaped = false,
            (false, '\\') => escaped = true,
            (false, '"') => {
                end = Some(i);
                break;
            }
            _ => {}
        }
    }
    serde_json::from_str::<String>(&format!("\"{}\"", &rest[..end?])).ok()
}

/// The raw token after the first `"key":` (true/false/number).
fn json_raw<'a>(hay: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\":");
    let start = hay.find(&pat)? + pat.len();
    let rest = &hay[start..];
    let end = rest.find([',', '}', ']']).unwrap_or(rest.len());
    Some(rest[..end].trim())
}

struct Inner {
    http: reqwest::Client,
    session: RwLock<Option<Session>>,
    config: RwLock<Option<SiteConfig>>,
    /// Serializes config refreshes.
    refreshing: tokio::sync::Mutex<()>,
    config_file: std::path::PathBuf,
    /// Notified whenever the session's cookies change (rotation) or it expires.
    session_changed: Notify,
    /// Bumped on sign-in/out so stale work (history pings) can tell.
    epoch: Mutex<u64>,
}

/// Cheap to clone; all clones share state.
#[derive(Clone)]
pub struct Api {
    inner: Arc<Inner>,
}

impl Api {
    pub fn new(paths: &Paths, session: Option<Session>) -> Result<Api> {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .gzip(true)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .pool_idle_timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| Error::Other(format!("http client: {e}")))?;
        let config_file = paths.cache.join("site.json");
        // A cached config only applies to the same signed-in state.
        let cached: Option<SiteConfig> = load_json(&config_file).filter(|c: &SiteConfig| c.logged_in == session.is_some());
        Ok(Api {
            inner: Arc::new(Inner {
                http,
                session: RwLock::new(session),
                config: RwLock::new(cached),
                refreshing: tokio::sync::Mutex::new(()),
                config_file,
                session_changed: Notify::new(),
                epoch: Mutex::new(0),
            }),
        })
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.inner.http
    }

    pub fn session(&self) -> Option<Session> {
        self.inner.session.read().unwrap().clone()
    }

    pub fn is_signed_in(&self) -> bool {
        self.inner.session.read().unwrap().is_some()
    }

    pub fn epoch(&self) -> u64 {
        *self.inner.epoch.lock().unwrap()
    }

    /// Sign in (Some) or out (None). Drops the site config, which depends on it.
    pub fn set_session(&self, session: Option<Session>) {
        *self.inner.session.write().unwrap() = session;
        *self.inner.config.write().unwrap() = None;
        let _ = std::fs::remove_file(&self.inner.config_file);
        *self.inner.epoch.lock().unwrap() += 1;
        self.inner.session_changed.notify_waiters();
    }

    /// Resolves when the session changed (cookie rotation, expiry, sign-in/out).
    pub async fn session_changed(&self) {
        self.inner.session_changed.notified().await
    }

    /// The cached config, if any, without network.
    pub fn cached_config(&self) -> Option<SiteConfig> {
        self.inner.config.read().unwrap().clone()
    }

    /// The site config, fetched if missing or older than its TTL.
    pub async fn config(&self) -> Result<SiteConfig> {
        if let Some(c) = self.cached_config().filter(SiteConfig::is_fresh) {
            return Ok(c);
        }
        self.refresh_config().await
    }

    pub async fn refresh_config(&self) -> Result<SiteConfig> {
        let _guard = self.inner.refreshing.lock().await;
        if let Some(c) = self.cached_config().filter(|c| now().saturating_sub(c.fetched_at) < 5) {
            return Ok(c); // someone else just refreshed
        }
        let epoch = self.epoch();
        let req = self.authed(self.inner.http.get(format!("{ORIGIN}/")));
        let resp = send_with_retry(req).await?;
        self.absorb_cookies(&resp);
        let status = resp.status();
        if !status.is_success() {
            // Google answers malformed or revoked cookies with 400/401 here. Tell that apart
            // from a server problem: if the same page loads without the session, it's the session.
            if matches!(status.as_u16(), 400 | 401) && self.is_signed_in() && self.site_ok_anonymously().await {
                tracing::warn!("site rejects the stored session ({status})");
                self.expire_session();
                return Err(Error::SessionExpired);
            }
            return Err(Error::Network(format!("site returned {status}")));
        }
        let page = resp.text().await?;
        let cfg = SiteConfig::parse(&page).ok_or_else(|| Error::Protocol("site config not found in page".into()))?;
        if self.is_signed_in() && !cfg.logged_in {
            tracing::warn!("stored session is no longer signed in");
            self.expire_session();
            return Err(Error::SessionExpired);
        }
        if self.epoch() == epoch {
            *self.inner.config.write().unwrap() = Some(cfg.clone());
            if let Err(e) = save_json(&self.inner.config_file, &cfg) {
                tracing::debug!("could not cache site config: {e}");
            }
        }
        Ok(cfg)
    }

    async fn site_ok_anonymously(&self) -> bool {
        let req = self.inner.http.get(format!("{ORIGIN}/")).header("Cookie", "SOCS=CAI");
        matches!(send_with_retry(req).await, Ok(r) if r.status().is_success())
    }

    fn expire_session(&self) {
        *self.inner.session.write().unwrap() = None;
        *self.inner.config.write().unwrap() = None;
        *self.inner.epoch.lock().unwrap() += 1;
        self.inner.session_changed.notify_waiters();
    }

    fn authed(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let req = req
            .header("Origin", ORIGIN)
            .header("X-Origin", ORIGIN)
            .header("Referer", format!("{ORIGIN}/"));
        match self.session() {
            Some(s) => req
                .header("Cookie", s.cookie_header())
                .header("Authorization", s.authorization())
                .header("X-Goog-AuthUser", "0"),
            // Skip the EU consent interstitial for anonymous requests.
            None => req.header("Cookie", "SOCS=CAI"),
        }
    }

    fn absorb_cookies(&self, resp: &reqwest::Response) {
        let headers: Vec<&str> = resp.headers().get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()).collect();
        if headers.is_empty() {
            return;
        }
        let changed = {
            let mut guard = self.inner.session.write().unwrap();
            guard.as_mut().is_some_and(|s| s.apply_set_cookies(headers))
        };
        if changed {
            self.inner.session_changed.notify_waiters();
        }
    }

    /// POST `/youtubei/v1/<endpoint>` with the client context merged into `body`.
    pub async fn post(&self, endpoint: &str, mut body: Value) -> Result<Value> {
        let cfg = match self.config().await {
            Ok(c) => c,
            Err(Error::SessionExpired) => return Err(Error::SessionExpired),
            // Fall back to a cached (even stale) config, or defaults, when offline.
            Err(e) => self.cached_config().ok_or(e)?,
        };
        body["context"] = json!({
            "client": {
                "clientName": CLIENT_NAME,
                "clientVersion": cfg.client_version,
                "hl": cfg.hl,
                "gl": cfg.gl,
                "visitorData": cfg.visitor_data,
            },
            "user": {}
        });
        let url = format!("{ORIGIN}/youtubei/v1/{endpoint}?prettyPrint=false");
        let req = self
            .authed(self.inner.http.post(url))
            .header("X-Goog-Visitor-Id", &cfg.visitor_data)
            .header("X-Youtube-Client-Name", CLIENT_NAME_ID)
            .header("X-Youtube-Client-Version", &cfg.client_version)
            .json(&body);
        let resp = send_with_retry(req).await?;
        self.absorb_cookies(&resp);
        let status = resp.status();
        let value: Value = resp.json().await.unwrap_or(Value::Null);
        match status.as_u16() {
            200..=299 => Ok(value),
            401 if self.is_signed_in() => {
                self.expire_session();
                Err(Error::SessionExpired)
            }
            401 | 403 => Err(Error::SessionExpired),
            _ => Err(Error::Protocol(format!(
                "{endpoint}: HTTP {status}: {}",
                value["error"]["message"].as_str().unwrap_or("no message")
            ))),
        }
    }

    /// Signed GET used for playback-tracking pings.
    pub async fn get_signed(&self, url: &str, query: &[(&str, &str)]) -> Result<()> {
        let req = self.authed(self.inner.http.get(url).query(query));
        let resp = send_with_retry(req).await?;
        self.absorb_cookies(&resp);
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(Error::Network(format!("tracking ping: {}", resp.status())))
        }
    }

    // ---- endpoints --------------------------------------------------------------------

    pub async fn browse(&self, browse_id: &str, params: Option<&str>) -> Result<Value> {
        let mut body = json!({ "browseId": browse_id });
        if let Some(p) = params {
            body["params"] = p.into();
        }
        self.post("browse", body).await
    }

    pub async fn browse_continuation(&self, token: &str) -> Result<Value> {
        self.post("browse", json!({ "continuation": token })).await
    }

    pub async fn search(&self, query: &str, params: Option<&str>) -> Result<Value> {
        let mut body = json!({ "query": query });
        if let Some(p) = params {
            body["params"] = p.into();
        }
        self.post("search", body).await
    }

    pub async fn search_continuation(&self, token: &str) -> Result<Value> {
        self.post("search", json!({ "continuation": token })).await
    }

    /// The watch queue for a song and/or playlist (and radio when `params` say so).
    pub async fn next(&self, video_id: Option<&str>, playlist_id: Option<&str>, params: Option<&str>) -> Result<Value> {
        let mut body = json!({
            "enablePersistentPlaylistPanel": true,
            "isAudioOnly": true,
            "tunerSettingValue": "AUTOMIX_SETTING_NORMAL",
        });
        if let Some(v) = video_id {
            body["videoId"] = v.into();
        }
        if let Some(p) = playlist_id {
            body["playlistId"] = p.into();
        }
        if let Some(p) = params {
            body["params"] = p.into();
        }
        self.post("next", body).await
    }

    pub async fn next_continuation(&self, token: &str) -> Result<Value> {
        self.post(
            "next",
            json!({ "continuation": token, "enablePersistentPlaylistPanel": true, "isAudioOnly": true }),
        )
        .await
    }

    /// The player response for a song: streams (with challenges) and tracking URLs.
    pub async fn player(&self, video_id: &str, signature_timestamp: Option<u64>) -> Result<Value> {
        let mut body = json!({
            "videoId": video_id,
            "racyCheckOk": true,
            "contentCheckOk": true,
        });
        if let Some(sts) = signature_timestamp {
            body["playbackContext"] = json!({ "contentPlaybackContext": { "signatureTimestamp": sts, "html5Preference": "HTML5_PREF_WANTS" } });
        }
        self.post("player", body).await
    }

    pub async fn rate_song(&self, video_id: &str, status: LikeStatus) -> Result<()> {
        let ep = match status {
            LikeStatus::Like => "like/like",
            LikeStatus::Dislike => "like/dislike",
            LikeStatus::Indifferent => "like/removelike",
        };
        self.write(ep, json!({ "target": { "videoId": video_id } })).await.map(drop)
    }

    pub async fn rate_playlist(&self, playlist_id: &str, status: LikeStatus) -> Result<()> {
        let ep = match status {
            LikeStatus::Like => "like/like",
            LikeStatus::Dislike => "like/dislike",
            LikeStatus::Indifferent => "like/removelike",
        };
        self.write(ep, json!({ "target": { "playlistId": playlist_id } })).await.map(drop)
    }

    /// Library add/remove via a menu feedback token.
    pub async fn feedback(&self, token: &str) -> Result<()> {
        let v = self.write("feedback", json!({ "feedbackTokens": [token] })).await?;
        let ok = v["feedbackResponses"]
            .as_array()
            .is_none_or(|a| a.iter().all(|r| r["isProcessed"].as_bool() != Some(false)));
        if ok {
            Ok(())
        } else {
            Err(Error::Rejected("library change not processed".into()))
        }
    }

    pub async fn playlist_add(&self, playlist_id: &str, video_ids: &[String]) -> Result<()> {
        let actions: Vec<Value> = video_ids
            .iter()
            .map(|v| json!({ "action": "ACTION_ADD_VIDEO", "addedVideoId": v, "dedupeOption": "DEDUPE_OPTION_SKIP" }))
            .collect();
        let v = self
            .write("browse/edit_playlist", json!({ "playlistId": strip_vl(playlist_id), "actions": actions }))
            .await?;
        check_status(&v)
    }

    pub async fn playlist_remove(&self, playlist_id: &str, video_id: &str, set_video_id: &str) -> Result<()> {
        let action = json!({ "action": "ACTION_REMOVE_VIDEO", "removedVideoId": video_id, "setVideoId": set_video_id });
        let v = self
            .write(
                "browse/edit_playlist",
                json!({ "playlistId": strip_vl(playlist_id), "actions": [action] }),
            )
            .await?;
        check_status(&v)
    }

    pub async fn playlist_create(&self, title: &str, description: &str, privacy: &str, video_ids: &[String]) -> Result<String> {
        let v = self
            .write(
                "playlist/create",
                json!({ "title": title, "description": description, "privacyStatus": privacy, "videoIds": video_ids }),
            )
            .await?;
        v["playlistId"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| Error::Rejected("no playlist id returned".into()))
    }

    pub async fn playlist_delete(&self, playlist_id: &str) -> Result<()> {
        self.write("playlist/delete", json!({ "playlistId": strip_vl(playlist_id) }))
            .await
            .map(drop)
    }

    pub async fn account_menu(&self) -> Result<Value> {
        self.post("account/account_menu", json!({})).await
    }

    async fn write(&self, endpoint: &str, body: Value) -> Result<Value> {
        if !self.is_signed_in() {
            return Err(Error::SessionExpired);
        }
        self.post(endpoint, body).await
    }
}

fn strip_vl(id: &str) -> &str {
    id.strip_prefix("VL").unwrap_or(id)
}

fn check_status(v: &Value) -> Result<()> {
    match v["status"].as_str() {
        Some(s) if s.contains("SUCCEEDED") => Ok(()),
        Some(s) => Err(Error::Rejected(s.to_string())),
        None => Ok(()),
    }
}

/// Retries connection failures, timeouts and 5xx with backoff. 4xx are returned as-is.
async fn send_with_retry(req: reqwest::RequestBuilder) -> Result<reqwest::Response> {
    let mut attempt = 0;
    loop {
        let r = req.try_clone().ok_or_else(|| Error::Other("unclonable request".into()))?.send().await;
        let retry = match &r {
            Ok(resp) => resp.status().is_server_error(),
            Err(e) => e.is_timeout() || e.is_connect() || e.is_request(),
        };
        if !retry || attempt >= RETRIES {
            return match r {
                Ok(resp) if resp.status().is_server_error() => Err(Error::Network(format!("server error {}", resp.status()))),
                Ok(resp) => Ok(resp),
                Err(e) => Err(e.into()),
            };
        }
        attempt += 1;
        tokio::time::sleep(Duration::from_millis(400 * 3u64.pow(attempt - 1))).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_site_config() {
        let page = r#"ytcfg.set({"INNERTUBE_CLIENT_VERSION":"1.2026","VISITOR_DATA":"Cgt=abc","LOGGED_IN":true,"HL":"en","GL":"GR","IS_SUBSCRIBER":false}); x={"jsUrl":"/s/player/b6fad11a/player_es6.vflset/en_US/base.js"}"#;
        let c = SiteConfig::parse(page).unwrap();
        assert_eq!(c.client_version, "1.2026");
        assert_eq!(c.visitor_data, "Cgt=abc");
        assert!(c.logged_in);
        assert_eq!(c.premium, Some(false));
        assert_eq!(c.gl, "GR");
        assert_eq!(c.player_id(), Some("b6fad11a"));
    }

    #[test]
    fn json_str_handles_escapes() {
        assert_eq!(json_str(r#"{"a":"x\"y","b":"z"}"#, "a").as_deref(), Some("x\"y"));
        assert_eq!(json_str(r#"{"b":"z"}"#, "a"), None);
    }
}
