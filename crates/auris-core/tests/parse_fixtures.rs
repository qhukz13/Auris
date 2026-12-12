//! Parser tests against real (anonymous, Greek-locale) responses captured 2026-12-12.
use auris_core::model::*;
use auris_core::parse;
use serde_json::Value;

fn load(name: &str) -> Value {
    let p = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

#[test]
fn search_all_has_top_result_and_filters() {
    let p = parse::page(&load("search_all"));
    assert!(p.filters.len() >= 4, "filters: {:?}", p.filters);
    let top = &p.sections[0].items[0];
    assert_eq!(top.kind, ItemKind::Artist);
    assert_eq!(top.title, "Daft Punk");
    assert!(top.browse_id.as_deref().unwrap().starts_with("UC"));
    let songs: Vec<_> = p.items().filter(|i| i.kind == ItemKind::Song).collect();
    assert!(songs.len() >= 3);
    assert!(songs.iter().all(|s| s.video_id.is_some()));
    assert!(songs.iter().any(|s| s.artists.iter().any(|a| a.name == "Daft Punk")));
}

#[test]
fn search_filtered_is_one_list_with_continuation() {
    let p = parse::page(&load("search_filtered"));
    let s = p.sections.iter().find(|s| s.items.len() >= 10).expect("result shelf");
    assert_eq!(s.layout, Layout::List);
    assert!(s.continuation.is_some());
    assert!(p.filters.iter().any(|f| f.selected));
}

#[test]
fn album_tracks_inherit_artist_and_album() {
    let p = parse::page(&load("album"));
    let h = p.header.as_ref().unwrap();
    assert_eq!(h.title, "Discovery");
    assert_eq!(h.artists[0].name, "Daft Punk");
    assert!(h.play.as_ref().unwrap().playlist_id.as_deref().unwrap().starts_with("OLAK"));
    let tracks = &p.sections[0];
    assert_eq!(tracks.items.len(), 14);
    let first = &tracks.items[0];
    assert_eq!(first.title, "One More Time");
    assert_eq!(first.duration_secs, Some(321));
    assert_eq!(first.kind, ItemKind::Song);
    assert_eq!(first.artists[0].name, "Daft Punk");
    assert_eq!(first.album.as_ref().unwrap().name, "Discovery");
    assert!(first.set_video_id.is_some());
    // "other versions"/related carousel after the tracklist
    assert!(p.sections.iter().any(|s| s.layout == Layout::Carousel));
}

#[test]
fn artist_page_has_header_shuffle_radio_and_shelves() {
    let p = parse::page(&load("artist"));
    let h = p.header.as_ref().unwrap();
    assert!(!h.title.is_empty());
    assert!(h.play.as_ref().unwrap().playlist_id.is_some());
    assert!(h.radio.as_ref().unwrap().playlist_id.as_deref().unwrap().starts_with("RDEM"));
    assert!(p.sections.len() >= 5, "{}", p.sections.len());
    assert!(p.sections.iter().any(|s| s.items.iter().any(|i| i.kind == ItemKind::Album)));
    assert!(p.sections.iter().any(|s| s.more.is_some()));
}

#[test]
fn playlist_tracks() {
    let p = parse::page(&load("playlist"));
    let h = p.header.as_ref().unwrap();
    assert!(!h.title.is_empty());
    let s = p.sections.iter().max_by_key(|s| s.items.len()).unwrap();
    assert_eq!(s.items.len(), 74);
    assert!(
        s.items
            .iter()
            .all(|i| i.video_id.is_some() && !i.artists.is_empty() && i.duration_secs.is_some()),
        "{:#?}",
        s.items.iter().find(|i| i.artists.is_empty() || i.duration_secs.is_none())
    );
}

#[test]
fn home_shelves_and_paging() {
    let p = parse::page(&load("home"));
    assert!(p.sections.len() >= 2);
    assert!(p.continuation.is_some());
    assert!(p.sections.iter().all(|s| s.title.is_some()));
    assert!(
        p.items()
            .all(|i| i.browse_id.is_some() || i.video_id.is_some() || i.playlist_id.is_some())
    );
}

#[test]
fn radio_queue() {
    let p = parse::page(&load("next_radio"));
    let s = &p.sections[0];
    assert_eq!(s.items.len(), 50);
    assert!(s.continuation.is_some(), "radio continuation");
    let first = &s.items[0];
    assert_eq!(first.video_id.as_deref(), Some("4D7u5KF7SP8"));
    assert_eq!(first.duration_secs, Some(370));
    assert_eq!(first.artists[0].name, "Daft Punk");
    let t = Track::from_item(first).unwrap();
    assert!(t.artist_line().starts_with("Daft Punk"));
}
