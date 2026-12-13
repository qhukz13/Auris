//! Where things are kept.
//!
//! - The session: the desktop Secret Service (GNOME Keyring, KWallet, KeePassXC...)
//!   when one answers on `org.freedesktop.secrets`, otherwise a `0600` file in a `0700`
//!   directory. That is the same protection a browser profile's cookie store gets
//!   on a desktop without a keyring.
//! - Non-secret state (queue, volume, settings) and caches: plain JSON files.
//!
//! `AURIS_SECRET_BACKEND=file|secret-service` forces a backend.

use std::collections::HashMap;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::{Error, Result};
use crate::session::Session;

#[derive(Debug, Clone)]
pub struct Paths {
    /// `$XDG_DATA_HOME/auris`: session file (fallback backend) and app state.
    pub data: PathBuf,
    /// `$XDG_CACHE_HOME/auris`: player scripts, site config; safe to delete.
    pub cache: PathBuf,
}

impl Paths {
    pub fn from_env() -> Paths {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
        let xdg = |var: &str, fallback: &str| {
            std::env::var_os(var)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(fallback))
        };
        Paths {
            data: xdg("XDG_DATA_HOME", ".local/share").join("auris"),
            cache: xdg("XDG_CACHE_HOME", ".cache").join("auris"),
        }
    }

    /// For tests and the dev CLI: everything under one directory.
    pub fn under(root: &Path) -> Paths {
        Paths {
            data: root.join("data"),
            cache: root.join("cache"),
        }
    }

    pub fn ensure(&self) -> Result<()> {
        for d in [&self.data, &self.cache] {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(d)?;
        }
        Ok(())
    }
}

/// Write `bytes` to `path` atomically (temp file + rename) with the given mode.
pub fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(mode)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn load_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = std::fs::read(path).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(v) => Some(v),
        Err(e) => {
            tracing::warn!(file = %path.display(), "ignoring unreadable state file: {e}");
            None
        }
    }
}

pub fn save_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    write_atomic(path, &serde_json::to_vec(value)?, 0o600)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Backend {
    SecretService,
    File,
}

const ATTRS: [(&str, &str); 2] = [("application", "auris"), ("kind", "youtube-music-session")];
const SS_TIMEOUT: Duration = Duration::from_secs(3);

pub struct SessionStore {
    file: PathBuf,
    forced: Option<Backend>,
}

impl SessionStore {
    pub fn new(paths: &Paths) -> SessionStore {
        let forced = match std::env::var("AURIS_SECRET_BACKEND").as_deref() {
            Ok("file") => Some(Backend::File),
            Ok("secret-service") => Some(Backend::SecretService),
            _ => None,
        };
        SessionStore {
            file: paths.data.join("session"),
            forced,
        }
    }

    pub fn file_only(paths: &Paths) -> SessionStore {
        SessionStore {
            file: paths.data.join("session"),
            forced: Some(Backend::File),
        }
    }

    /// The stored session, if any, and where it came from.
    pub async fn load(&self) -> Result<Option<(Session, Backend)>> {
        if self.forced != Some(Backend::File) {
            match tokio::time::timeout(SS_TIMEOUT, ss_load()).await {
                Ok(Ok(Some(header))) => {
                    if let Some(s) = Session::from_cookie_header(&header) {
                        return Ok(Some((s, Backend::SecretService)));
                    }
                }
                Ok(Ok(None)) => {}
                Ok(Err(e)) => tracing::info!("secret service unavailable: {e}"),
                Err(_) => tracing::info!("secret service timed out"),
            }
            if self.forced == Some(Backend::SecretService) {
                return Ok(None);
            }
        }
        match std::fs::read_to_string(&self.file) {
            Ok(h) => {
                let s = Session::from_cookie_header(h.trim());
                if s.is_none() {
                    tracing::warn!("stored session file is unusable; starting signed out");
                }
                Ok(s.map(|s| (s, Backend::File)))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Store the session; returns the backend that took it.
    pub async fn save(&self, session: &Session) -> Result<Backend> {
        let header = session.cookie_header();
        if self.forced != Some(Backend::File) {
            match tokio::time::timeout(SS_TIMEOUT, ss_save(&header)).await {
                Ok(Ok(())) => {
                    // Don't leave a stale plaintext copy behind.
                    let _ = std::fs::remove_file(&self.file);
                    return Ok(Backend::SecretService);
                }
                Ok(Err(e)) => tracing::info!("secret service unavailable, using file: {e}"),
                Err(_) => tracing::info!("secret service timed out, using file"),
            }
            if self.forced == Some(Backend::SecretService) {
                return Err(Error::Storage("secret service unavailable".into()));
            }
        }
        if let Some(dir) = self.file.parent() {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        }
        write_atomic(&self.file, header.as_bytes(), 0o600)?;
        Ok(Backend::File)
    }

    /// Remove the session from every backend (sign-out).
    pub async fn clear(&self) -> Result<()> {
        if self.forced != Some(Backend::File) {
            let _ = tokio::time::timeout(SS_TIMEOUT, ss_clear()).await;
        }
        match std::fs::remove_file(&self.file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

type SsResult<T> = std::result::Result<T, secret_service::Error>;

fn attrs() -> HashMap<&'static str, &'static str> {
    ATTRS.into_iter().collect()
}

async fn ss_load() -> SsResult<Option<String>> {
    use secret_service::{EncryptionType, SecretService};
    let ss = SecretService::connect(EncryptionType::Dh).await?;
    let found = ss.search_items(attrs()).await?;
    let item = match (found.unlocked.into_iter().next(), found.locked.into_iter().next()) {
        (Some(i), _) => i,
        (None, Some(i)) => {
            i.unlock().await?;
            i
        }
        (None, None) => return Ok(None),
    };
    let secret = item.get_secret().await?;
    Ok(String::from_utf8(secret).ok())
}

async fn ss_save(header: &str) -> SsResult<()> {
    use secret_service::{EncryptionType, SecretService};
    let ss = SecretService::connect(EncryptionType::Dh).await?;
    let col = ss.get_default_collection().await?;
    if col.is_locked().await? {
        col.unlock().await?;
    }
    col.create_item("Auris: YouTube Music session", attrs(), header.as_bytes(), true, "text/plain")
        .await?;
    Ok(())
}

async fn ss_clear() -> SsResult<()> {
    use secret_service::{EncryptionType, SecretService};
    let ss = SecretService::connect(EncryptionType::Dh).await?;
    let found = ss.search_items(attrs()).await?;
    for item in found.unlocked.iter().chain(found.locked.iter()) {
        item.delete().await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn file_backend_roundtrip_with_private_permissions() {
        let dir = std::env::temp_dir().join(format!("auris-store-test-{}", std::process::id()));
        let paths = Paths::under(&dir);
        let store = SessionStore::file_only(&paths);
        assert!(store.load().await.unwrap().is_none());
        let s = Session::from_cookie_header("SAPISID=x; SID=y").unwrap();
        assert_eq!(store.save(&s).await.unwrap(), Backend::File);
        let (loaded, backend) = store.load().await.unwrap().unwrap();
        assert_eq!((loaded, backend), (s, Backend::File));
        let mode = std::fs::metadata(paths.data.join("session")).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let dmode = std::fs::metadata(&paths.data).unwrap().permissions().mode() & 0o777;
        assert_eq!(dmode, 0o700);
        store.clear().await.unwrap();
        assert!(store.load().await.unwrap().is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
