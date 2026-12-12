//! The data the UI renders. Serialized to the frontend as camelCase JSON; the
//! TypeScript mirror is `ui/src/types.ts`. Keep both in sync.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Thumbnail {
    pub url: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemKind {
    /// An audio track (YouTube's "ATV" / official song).
    Song,
    /// A music video or user upload; plays as audio here.
    Video,
    Episode,
    Album,
    Playlist,
    Artist,
    Podcast,
    /// Navigation-only entries (mood/genre buttons and similar).
    Link,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ref {
    pub name: String,
    /// browseId to open (artist channel, album), when YouTube links it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LikeStatus {
    Like,
    Dislike,
    Indifferent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub kind: ItemKind,
    pub title: String,
    /// The secondary line as YouTube writes it ("Song • Artist • 3:45").
    pub subtitle: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artists: Vec<Ref>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<Ref>,
    /// Playable id (songs, videos, episodes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_id: Option<String>,
    /// Playlist to play (albums, playlists, mixes; the watch playlist of a song).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist_id: Option<String>,
    /// Page to open (albums, playlists, artists, moods).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browse_id: Option<String>,
    /// Extra navigation params that go with `browse_id`/`playlist_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub thumbnails: Vec<Thumbnail>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub explicit: bool,
    /// Position id inside a playlist, needed to remove it from that playlist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_video_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub like_status: Option<LikeStatus>,
    /// Library toggle tokens, when the item's menu offers "Save to library".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<LibraryToggle>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryToggle {
    pub in_library: bool,
    pub add_token: String,
    pub remove_token: String,
}

impl Item {
    pub fn new(kind: ItemKind, title: impl Into<String>) -> Item {
        Item {
            kind,
            title: title.into(),
            subtitle: String::new(),
            artists: vec![],
            album: None,
            video_id: None,
            playlist_id: None,
            browse_id: None,
            params: None,
            duration_secs: None,
            thumbnails: vec![],
            explicit: false,
            set_video_id: None,
            like_status: None,
            library: None,
        }
    }

    pub fn is_playable(&self) -> bool {
        self.video_id.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Layout {
    /// Rows (tracklists, search results).
    List,
    /// Horizontal cards (home shelves).
    Carousel,
    /// Grid of cards (library, moods).
    Grid,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub layout: Layout,
    pub items: Vec<Item>,
    /// Token for `continuation(...)` to fetch more items of this section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<String>,
    /// Browse target of the shelf's "More" link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<Item>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Filter {
    pub label: String,
    /// Params to pass back: to `search` (with the same query), or to `browse` with
    /// `browse_id` when set (home mood chips).
    pub params: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browse_id: Option<String>,
    pub selected: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Header {
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subtitle: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub second_subtitle: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub thumbnails: Vec<Thumbnail>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artists: Vec<Ref>,
    /// What "Play" plays (album/playlist audio playlist, artist shuffle).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play: Option<WatchTarget>,
    /// Radio of this page's subject.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radio: Option<WatchTarget>,
    /// Owned by the signed-in account (editable playlist).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub editable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchTarget {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<Header>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Filter>,
    pub sections: Vec<Section>,
    /// More sections (home feed paging).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<String>,
    /// For a watch queue (`next`): where autoplay/radio continues after the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automix: Option<WatchTarget>,
}

impl Page {
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.sections.iter().flat_map(|s| s.items.iter())
    }
}

/// What the queue holds: the playable subset of an [`Item`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub video_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artists: Vec<Ref>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<Ref>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub thumbnails: Vec<Thumbnail>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub explicit: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub like_status: Option<LikeStatus>,
}

impl Track {
    pub fn from_item(item: &Item) -> Option<Track> {
        Some(Track {
            video_id: item.video_id.clone()?,
            title: item.title.clone(),
            artists: item.artists.clone(),
            album: item.album.clone(),
            duration_secs: item.duration_secs,
            thumbnails: item.thumbnails.clone(),
            explicit: item.explicit,
            like_status: item.like_status,
        })
    }

    pub fn artist_line(&self) -> String {
        self.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub photo: Vec<Thumbnail>,
    pub premium: bool,
}
