//! Page-level reads the UI asks for: fetch + parse in one call.

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::innertube::Api;
use crate::model::{Account, Page};
use crate::parse;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LibrarySection {
    Playlists,
    Songs,
    Albums,
    Artists,
    /// The "Liked music" auto-playlist.
    Liked,
    History,
}

impl LibrarySection {
    pub fn browse_id(self) -> &'static str {
        match self {
            LibrarySection::Playlists => "FEmusic_liked_playlists",
            LibrarySection::Songs => "FEmusic_liked_videos",
            LibrarySection::Albums => "FEmusic_liked_albums",
            LibrarySection::Artists => "FEmusic_library_corpus_track_artists",
            LibrarySection::Liked => "VLLM",
            LibrarySection::History => "FEmusic_history",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ContinuationKind {
    Browse,
    Search,
    Next,
}

pub async fn home(api: &Api, params: Option<&str>) -> Result<Page> {
    Ok(parse::page(&api.browse("FEmusic_home", params).await?))
}

pub async fn explore(api: &Api) -> Result<Page> {
    Ok(parse::page(&api.browse("FEmusic_explore", None).await?))
}

pub async fn library(api: &Api, section: LibrarySection) -> Result<Page> {
    if !api.is_signed_in() {
        return Err(crate::Error::SessionExpired);
    }
    let id = section.browse_id();
    Ok(with_playlist_play(parse::page(&api.browse(id, None).await?), id))
}

pub async fn browse(api: &Api, browse_id: &str, params: Option<&str>) -> Result<Page> {
    Ok(with_playlist_play(parse::page(&api.browse(browse_id, params).await?), browse_id))
}

/// Some playlist headers (Liked Music, auto playlists) have no play button; a playlist
/// page's browse id is "VL" + its playlist id, so play that.
fn with_playlist_play(mut page: Page, browse_id: &str) -> Page {
    if let (Some(h), Some(pl)) = (page.header.as_mut(), browse_id.strip_prefix("VL"))
        && h.play.is_none()
    {
        h.play = Some(crate::model::WatchTarget {
            video_id: None,
            playlist_id: Some(pl.to_owned()),
            params: None,
        });
    }
    page
}

pub async fn search(api: &Api, query: &str, params: Option<&str>) -> Result<Page> {
    Ok(parse::page(&api.search(query, params).await?))
}

pub async fn continuation(api: &Api, token: &str, kind: ContinuationKind) -> Result<Page> {
    let v = match kind {
        ContinuationKind::Browse => api.browse_continuation(token).await?,
        ContinuationKind::Search => api.search_continuation(token).await?,
        ContinuationKind::Next => api.next_continuation(token).await?,
    };
    Ok(parse::continuation(&v))
}

/// Name and photo of the signed-in account, with Premium from the site config.
pub async fn account(api: &Api) -> Result<Account> {
    let premium = api.config().await?.premium.unwrap_or(false);
    let v = api.account_menu().await?;
    parse::account(&v, premium).ok_or_else(|| crate::Error::Protocol("account menu without account header".into()))
}
