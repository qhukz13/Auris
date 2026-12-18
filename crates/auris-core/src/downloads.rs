//! Private offline audio. Neither a stream URL nor tracking data is persisted.
use crate::{
    Error, Result,
    innertube::Api,
    model::Track,
    resolver::{Resolver, Stream},
    store::{load_json, save_json},
};
use serde::{Deserialize, Serialize};
use std::{
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::io::AsyncWriteExt;

const LIMIT: u64 = 512 * 1024 * 1024;
#[derive(Serialize, Deserialize)]
struct Record {
    track: Track,
    bytes: u64,
    itag: u64,
    mime: String,
    bitrate: u64,
}

fn valid(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

fn record(dir: &Path, id: &str) -> Option<Record> {
    if !valid(id) {
        return None;
    }
    let item: Record = load_json(&dir.join(format!("{id}.json")))?;
    let audio = dir.join(format!("{id}.audio")).symlink_metadata().ok()?;
    (item.track.video_id == id && audio.is_file() && item.bytes > 0 && item.bytes == audio.len()).then_some(item)
}

struct Partial(PathBuf);
impl Drop for Partial {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub struct Downloads {
    root: PathBuf,
    writer: tokio::sync::Mutex<()>,
}
impl Downloads {
    pub fn new(data: &Path) -> Self {
        Self {
            root: data.join("downloads"),
            writer: tokio::sync::Mutex::new(()),
        }
    }

    fn folder(&self, api: &Api) -> Result<PathBuf> {
        let session = api.session().ok_or(Error::SessionExpired)?;
        Ok(self.root.join(session.download_scope()))
    }

    pub fn local(&self, api: &Api, id: &str) -> Option<Stream> {
        if api.cached_config().is_some_and(|c| c.premium == Some(false)) {
            return None;
        }
        let dir = self.folder(api).ok()?;
        let item = record(&dir, id)?;
        Some(Stream {
            video_id: id.to_owned(),
            url: url::Url::from_file_path(dir.join(format!("{id}.audio"))).ok()?.into(),
            itag: item.itag,
            mime: item.mime,
            bitrate: item.bitrate,
            content_length: Some(item.bytes),
            duration_secs: item.track.duration_secs,
            loudness_db: None,
            expires_at: u64::MAX,
            tracking: None,
        })
    }

    pub fn list(&self, api: &Api) -> Result<Vec<Track>> {
        let dir = self.folder(api)?;
        if !dir.try_exists()? {
            return Ok(vec![]);
        }
        let mut items = Vec::new();
        for entry in std::fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|s| s == "json")
                && let Some(id) = path.file_stem().and_then(|s| s.to_str())
                && let Some(item) = record(&dir, id)
            {
                items.push((path.metadata().and_then(|m| m.modified()).ok(), item.track));
            }
        }
        items.sort_by_key(|(date, _)| std::cmp::Reverse(*date));
        Ok(items.into_iter().map(|(_, track)| track).collect())
    }

    pub async fn remove(&self, api: &Api, id: &str) -> Result<()> {
        if !valid(id) {
            return Err(Error::Other("Invalid song ID".into()));
        }
        let _lock = self.writer.lock().await;
        let dir = self.folder(api)?;
        for ext in ["audio", "json", "part"] {
            let path = dir.join(format!("{id}.{ext}"));
            if path.try_exists()? {
                std::fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    pub async fn save(&self, api: &Api, resolver: &Resolver, mut track: Track) -> Result<()> {
        let id = track.video_id.clone();
        if !valid(&id) {
            return Err(Error::Other("Invalid song ID".into()));
        }
        let epoch = api.epoch();
        let dir = self.folder(api)?;
        let _lock = self.writer.lock().await;
        if epoch != api.epoch() {
            return Err(Error::SessionExpired);
        }
        if record(&dir, &id).is_some() {
            return Ok(());
        }
        if api.config().await?.premium != Some(true) {
            return Err(Error::PremiumRequired);
        }
        let stream = resolver.resolve(&id).await?;
        let url = url::Url::parse(&stream.url).map_err(|_| Error::Protocol("invalid audio URL".into()))?;
        if url.scheme() != "https" || !url.host_str().is_some_and(|h| h.ends_with(".googlevideo.com")) || !stream.mime.starts_with("audio/") {
            return Err(Error::Rejected("Unsupported audio source".into()));
        }
        let length = stream
            .content_length
            .filter(|n| (1..=LIMIT).contains(n))
            .ok_or_else(|| Error::Other("Download requires a known size up to 512 MiB".into()))?;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        let part = Partial(dir.join(format!("{id}.part")));
        if part.0.try_exists()? {
            std::fs::remove_file(&part.0)?;
        }
        let mut file = tokio::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&part.0)
            .await?;
        let mut resp = api.http().get(url).timeout(Duration::from_secs(600)).send().await?.error_for_status()?;
        let mut bytes = 0;
        while let Some(chunk) = resp.chunk().await? {
            if epoch != api.epoch() {
                return Err(Error::SessionExpired);
            }
            bytes += chunk.len() as u64;
            if bytes > length {
                return Err(Error::Protocol("Unexpected download size".into()));
            }
            file.write_all(&chunk).await?;
        }
        if bytes != length {
            return Err(Error::Other("Incomplete download. Please retry.".into()));
        }
        file.flush().await?;
        file.sync_all().await?;
        if epoch != api.epoch() {
            return Err(Error::SessionExpired);
        }
        let audio = dir.join(format!("{id}.audio"));
        std::fs::rename(&part.0, &audio)?;
        track.duration_secs = stream.duration_secs.or(track.duration_secs);
        let item = Record {
            track,
            bytes,
            itag: stream.itag,
            mime: stream.mime,
            bitrate: stream.bitrate,
        };
        if let Err(e) = save_json(&dir.join(format!("{id}.json")), &item) {
            let _ = std::fs::remove_file(audio);
            return Err(e);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{session::Session, store::Paths};
    #[tokio::test]
    async fn private_complete_audio_only() {
        let root = std::env::temp_dir().join(format!("auris-offline-{}", fastrand::u64(..)));
        let paths = Paths::under(&root);
        paths.ensure().unwrap();
        let session = Session::from_cookie_header("SAPISID=fixture").unwrap();
        let api = Api::new(&paths, Some(session.clone())).unwrap();
        let store = Downloads::new(&paths.data);
        let id = "abcdefghijk";
        assert!(store.remove(&api, "../state").await.is_err());
        let dir = store.folder(&api).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let track: Track = serde_json::from_value(serde_json::json!({"videoId":id,"title":"Test"})).unwrap();
        let item = Record {
            track,
            bytes: 4,
            itag: 251,
            mime: "audio/webm".into(),
            bitrate: 160000,
        };
        save_json(&dir.join(format!("{id}.json")), &item).unwrap();
        let audio = dir.join(format!("{id}.audio"));
        std::fs::write(&audio, b"bad").unwrap();
        assert!(store.list(&api).unwrap().is_empty());
        assert!(store.local(&api, id).is_none());
        std::fs::write(&audio, b"test").unwrap();
        assert_eq!(store.list(&api).unwrap().len(), 1);
        let stream = store.local(&api, id).unwrap();
        assert!(stream.url.starts_with("file:///") && stream.tracking.is_none());
        api.set_session(Session::from_cookie_header("SAPISID=another"));
        assert!(store.list(&api).unwrap().is_empty());
        api.set_session(None);
        assert!(store.local(&api, id).is_none());
        api.set_session(Some(session));
        store.remove(&api, id).await.unwrap();
        assert!(!audio.exists());
        assert!(store.list(&api).unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
}
