//! Turns any browse / search / next response into a [`Page`].
//!
//! One lenient walker instead of a parser per page type: it visits the response in
//! document order, turns every known shelf renderer into a [`Section`] and every known
//! item renderer inside it into an [`Item`]. Unknown renderers are skipped, never fatal,
//! so YouTube adding a new shelf type loses that shelf, not the page. Nothing here
//! depends on the display language.

use serde_json::Value;

use crate::model::*;

/// Keys that never contain page content (and can be huge).
const SKIP_KEYS: &[&str] = &[
    "frameworkUpdates",
    "responseContext",
    "trackingParams",
    "menu",
    "microformat",
    "header",
    "background",
];

pub fn page(v: &Value) -> Page {
    let mut p = Page {
        header: header(v),
        ..Default::default()
    };
    let mut w = Walker { page: &mut p, loose: false };
    w.walk(v);
    if let Some(h) = p.header.clone() {
        inherit_from_header(&mut p, &h);
    }
    p.sections.retain(|s| !s.items.is_empty() || s.continuation.is_some());
    p
}

/// Items of a continuation response, as one or more sections.
pub fn continuation(v: &Value) -> Page {
    page(v)
}

struct Walker<'a> {
    page: &'a mut Page,
    /// The last section is an empty header shelf or a run of loose items: bare items
    /// that follow belong to it (search results now come as one item per section).
    loose: bool,
}

impl Walker<'_> {
    fn walk(&mut self, v: &Value) {
        match v {
            Value::Object(map) => {
                for (k, child) in map {
                    if SKIP_KEYS.contains(&k.as_str()) {
                        continue;
                    }
                    if !self.visit(k, child) {
                        self.walk(child);
                    }
                }
            }
            Value::Array(a) => a.iter().for_each(|c| self.walk(c)),
            _ => {}
        }
    }

    /// Handle a known renderer; returns false to keep descending.
    fn visit(&mut self, key: &str, r: &Value) -> bool {
        match key {
            "musicShelfRenderer" | "musicShelfContinuation" | "musicPlaylistShelfRenderer" | "musicPlaylistShelfContinuation" => {
                self.push(Section {
                    title: text(&r["title"]),
                    layout: Layout::List,
                    items: items_of(&r["contents"]),
                    continuation: shelf_continuation(r),
                    more: more_link(&r["bottomEndpoint"]),
                });
                true
            }
            "musicCarouselShelfRenderer" => {
                let h = &r["header"]["musicCarouselShelfBasicHeaderRenderer"];
                let more = more_link(&h["moreContentButton"]["buttonRenderer"]["navigationEndpoint"]);
                let items = items_of(&r["contents"]);
                let layout = if items.iter().all(|i| i.kind == ItemKind::Song || i.kind == ItemKind::Video)
                    && r["contents"][0].get("musicResponsiveListItemRenderer").is_some()
                {
                    Layout::List
                } else {
                    Layout::Carousel
                };
                self.push(Section {
                    title: text(&h["title"]),
                    layout,
                    items,
                    continuation: None,
                    more,
                });
                true
            }
            "gridRenderer" | "gridContinuation" => {
                self.push(Section {
                    title: text(&r["header"]["gridHeaderRenderer"]["title"]),
                    layout: Layout::Grid,
                    items: items_of(&r["items"]),
                    continuation: shelf_continuation(r),
                    more: None,
                });
                true
            }
            "playlistPanelRenderer" | "playlistPanelContinuation" => {
                self.push(Section {
                    title: text(&r["title"]),
                    layout: Layout::List,
                    items: items_of(&r["contents"]),
                    continuation: shelf_continuation(r),
                    more: None,
                });
                true
            }
            "musicCardShelfRenderer" => {
                let mut items = vec![];
                let top = card_item(r);
                let mut rest = items_of(&r["contents"]);
                // Songs listed under an artist card are that artist's; YouTube omits it.
                if let Some(t) = top.as_ref().filter(|t| t.kind == ItemKind::Artist) {
                    for it in rest.iter_mut().filter(|i| i.artists.is_empty()) {
                        it.artists.push(Ref {
                            name: t.title.clone(),
                            id: t.browse_id.clone(),
                        });
                    }
                }
                items.extend(top);
                items.append(&mut rest);
                self.push(Section {
                    title: text(&r["header"]["musicCardShelfHeaderBasicRenderer"]["title"]),
                    layout: Layout::List,
                    items,
                    continuation: None,
                    more: None,
                });
                true
            }
            "appendContinuationItemsAction" => {
                let c = &r["continuationItems"];
                self.push(Section {
                    title: None,
                    layout: Layout::List,
                    items: items_of(c),
                    continuation: trailing_continuation(c),
                    more: None,
                });
                true
            }
            "sectionListRenderer" | "sectionListContinuation" => {
                if let Some(t) = next_continuation(&r["continuations"]) {
                    self.page.continuation = Some(t);
                }
                self.walk(&r["header"]); // filter chips live here
                self.walk(&r["contents"]);
                true
            }
            "chipCloudChipRenderer" => {
                if let Some(f) = filter(r) {
                    self.page.filters.push(f);
                }
                true
            }
            "automixPreviewVideoRenderer" => {
                self.page.automix = watch_target(&r["content"]["automixPlaylistVideoRenderer"]["navigationEndpoint"]);
                true
            }
            // Items outside any shelf.
            "musicResponsiveListItemRenderer" | "musicTwoRowItemRenderer" => {
                let it = if key == "musicTwoRowItemRenderer" { two_row_item(r) } else { list_item(r) };
                if let Some(it) = it {
                    match self.page.sections.last_mut() {
                        Some(last) if self.loose => last.items.push(it),
                        _ => {
                            self.push(Section {
                                title: None,
                                layout: if key == "musicTwoRowItemRenderer" { Layout::Grid } else { Layout::List },
                                items: vec![it],
                                continuation: None,
                                more: None,
                            });
                            self.loose = true;
                        }
                    }
                }
                true
            }
            // Description shelf on playlist/album pages: fold into the header.
            "musicDescriptionShelfRenderer" => {
                if let (Some(h), Some(d)) = (self.page.header.as_mut(), text(&r["description"])) {
                    h.description.get_or_insert(d);
                }
                true
            }
            _ => false,
        }
    }

    fn push(&mut self, s: Section) {
        self.loose = s.items.is_empty() && s.continuation.is_none();
        self.page.sections.push(s);
    }
}

fn items_of(list: &Value) -> Vec<Item> {
    list.as_array().map(|a| a.iter().filter_map(item).collect()).unwrap_or_default()
}

/// One entry of a shelf's `contents`/`items`.
pub fn item(entry: &Value) -> Option<Item> {
    if let Some(r) = entry.get("musicResponsiveListItemRenderer") {
        return list_item(r);
    }
    if let Some(r) = entry.get("musicTwoRowItemRenderer") {
        return two_row_item(r);
    }
    if let Some(r) = entry.get("playlistPanelVideoRenderer") {
        return panel_item(r);
    }
    if let Some(r) = entry.get("playlistPanelVideoWrapperRenderer") {
        return item(&r["primaryRenderer"]);
    }
    if let Some(r) = entry.get("musicMultiRowListItemRenderer") {
        return multi_row_item(r);
    }
    if let Some(r) = entry.get("musicNavigationButtonRenderer") {
        let ep = &r["clickCommand"]["browseEndpoint"];
        let mut it = Item::new(ItemKind::Link, text(&r["buttonText"])?);
        it.browse_id = ep["browseId"].as_str().map(str::to_owned);
        it.params = ep["params"].as_str().map(str::to_owned);
        return Some(it);
    }
    None
}

fn list_item(r: &Value) -> Option<Item> {
    let cols: Vec<&Value> = r["flexColumns"]
        .as_array()?
        .iter()
        .map(|c| &c["musicResponsiveListItemFlexColumnRenderer"]["text"])
        .collect();
    let title_runs = cols.first()?;
    let title = text(title_runs)?;
    let mut sub_runs: Vec<&Value> = cols.iter().skip(1).flat_map(|c| runs(c)).collect();
    // Fixed columns hold the duration on album/playlist pages.
    let fixed: Vec<&Value> = r["fixedColumns"]
        .as_array()
        .map(|a| {
            a.iter()
                .flat_map(|c| runs(&c["musicResponsiveListItemFixedColumnRenderer"]["text"]))
                .collect()
        })
        .unwrap_or_default();

    let title_nav = &runs(title_runs).first().map(|r| &r["navigationEndpoint"]).unwrap_or(&Value::Null).clone();
    let play_nav = &r["overlay"]["musicItemThumbnailOverlayRenderer"]["content"]["musicPlayButtonRenderer"]["playNavigationEndpoint"];
    let video_id = r["playlistItemData"]["videoId"]
        .as_str()
        .or_else(|| title_nav["watchEndpoint"]["videoId"].as_str())
        .or_else(|| play_nav["watchEndpoint"]["videoId"].as_str())
        .map(str::to_owned);
    let browse = &r["navigationEndpoint"]["browseEndpoint"];
    let browse = if browse.is_null() { &title_nav["browseEndpoint"] } else { browse };

    // A row that links to an album/playlist/artist page is that page, even when its play
    // button carries the first song's id (search results do this).
    let page = page_kind(browse).filter(|k| matches!(k, ItemKind::Album | ItemKind::Playlist | ItemKind::Artist | ItemKind::Podcast));
    let video_id = if page.is_some() { None } else { video_id };
    let kind = match (page, &video_id) {
        (Some(k), _) => k,
        (None, Some(_)) => video_kind(title_nav).or_else(|| video_kind(play_nav)).unwrap_or(ItemKind::Song),
        (None, None) => page_kind(browse)?,
    };
    let mut it = Item::new(kind, title);
    it.video_id = video_id;
    it.browse_id = browse["browseId"].as_str().map(str::to_owned);
    it.params = browse["params"].as_str().map(str::to_owned);
    it.playlist_id = play_nav["watchPlaylistEndpoint"]["playlistId"]
        .as_str()
        .or_else(|| title_nav["watchEndpoint"]["playlistId"].as_str())
        .or_else(|| if page.is_some() { play_nav["watchEndpoint"]["playlistId"].as_str() } else { None })
        .map(str::to_owned);
    it.set_video_id = r["playlistItemData"]["playlistSetVideoId"].as_str().map(str::to_owned);
    it.thumbnails = thumbnails(&r["thumbnail"]);
    it.explicit = has_explicit_badge(&r["badges"]);
    sub_runs.extend(fixed.iter().copied());
    apply_runs(&mut it, &sub_runs);
    // Columns are separate cells (artist | album | plays): join them with separators,
    // leaving out a column that is only the duration.
    it.subtitle = cols
        .iter()
        .skip(1)
        .filter_map(|c| text(c))
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty() && parse_duration(t).is_none())
        .collect::<Vec<_>>()
        .join(" • ");
    // Playlist rows sometimes name the artist without linking it. Their artist column
    // is plain names ("A, B" or "A & B"); search rows use "Type • Artist • ..." instead,
    // so only take a column without " • " separators.
    if it.artists.is_empty()
        && it.video_id.is_some()
        && let Some(col) = cols.get(1)
    {
        let rs = runs(col);
        let joined: String = rs.iter().filter_map(|r| r["text"].as_str()).collect();
        if !rs.is_empty() && !joined.contains('•') && parse_duration(&joined).is_none() {
            it.artists.push(Ref {
                name: joined.trim().to_owned(),
                id: None,
            });
        }
    }
    apply_menu(&mut it, &r["menu"]);
    Some(it)
}

fn two_row_item(r: &Value) -> Option<Item> {
    let title = text(&r["title"])?;
    let nav = &r["navigationEndpoint"];
    let play_nav = &r["thumbnailOverlay"]["musicItemThumbnailOverlayRenderer"]["content"]["musicPlayButtonRenderer"]["playNavigationEndpoint"];
    let mut it = if let Some(vid) = nav["watchEndpoint"]["videoId"].as_str() {
        let mut it = Item::new(video_kind(nav).unwrap_or(ItemKind::Song), title);
        it.video_id = Some(vid.to_owned());
        it.playlist_id = nav["watchEndpoint"]["playlistId"].as_str().map(str::to_owned);
        it
    } else if let Some(pl) = nav["watchPlaylistEndpoint"]["playlistId"].as_str() {
        let mut it = Item::new(ItemKind::Playlist, title);
        it.playlist_id = Some(pl.to_owned());
        it
    } else {
        let b = &nav["browseEndpoint"];
        let mut it = Item::new(page_kind(b)?, title);
        it.browse_id = b["browseId"].as_str().map(str::to_owned);
        it.params = b["params"].as_str().map(str::to_owned);
        it.playlist_id = play_nav["watchPlaylistEndpoint"]["playlistId"].as_str().map(str::to_owned);
        it
    };
    it.thumbnails = thumbnails(&r["thumbnailRenderer"]);
    it.explicit = has_explicit_badge(&r["subtitleBadges"]);
    apply_runs(&mut it, &runs(&r["subtitle"]));
    apply_menu(&mut it, &r["menu"]);
    Some(it)
}

fn panel_item(r: &Value) -> Option<Item> {
    let vid = r["videoId"].as_str()?;
    let nav = &r["navigationEndpoint"];
    let mut it = Item::new(video_kind(nav).unwrap_or(ItemKind::Song), text(&r["title"])?);
    it.video_id = Some(vid.to_owned());
    it.playlist_id = nav["watchEndpoint"]["playlistId"].as_str().map(str::to_owned);
    it.set_video_id = r["playlistSetVideoId"].as_str().map(str::to_owned);
    it.thumbnails = thumbnails(&r["thumbnail"]);
    it.explicit = has_explicit_badge(&r["badges"]);
    let mut rs = runs(&r["longBylineText"]);
    rs.extend(runs(&r["lengthText"]));
    apply_runs(&mut it, &rs);
    apply_menu(&mut it, &r["menu"]);
    Some(it)
}

fn multi_row_item(r: &Value) -> Option<Item> {
    let nav = &r["onTap"]["watchEndpoint"];
    let mut it = Item::new(ItemKind::Episode, text(&r["title"])?);
    it.video_id = nav["videoId"].as_str().map(str::to_owned);
    it.thumbnails = thumbnails(&r["thumbnail"]);
    apply_runs(&mut it, &runs(&r["subtitle"]));
    Some(it)
}

/// The top-result card of a search.
fn card_item(r: &Value) -> Option<Item> {
    let title_runs = runs(&r["title"]);
    let nav = title_runs
        .first()
        .map(|t| &t["navigationEndpoint"])
        .filter(|n| !n.is_null())
        .unwrap_or(&r["onTap"]);
    let title = text(&r["title"])?;
    let mut it = if let Some(vid) = nav["watchEndpoint"]["videoId"].as_str() {
        let mut it = Item::new(video_kind(nav).unwrap_or(ItemKind::Song), title);
        it.video_id = Some(vid.to_owned());
        it
    } else {
        let b = &nav["browseEndpoint"];
        let mut it = Item::new(page_kind(b)?, title);
        it.browse_id = b["browseId"].as_str().map(str::to_owned);
        it.params = b["params"].as_str().map(str::to_owned);
        it
    };
    it.thumbnails = thumbnails(&r["thumbnail"]);
    apply_runs(&mut it, &runs(&r["subtitle"]));
    apply_menu(&mut it, &r["menu"]);
    Some(it)
}

/// Fill artists/album/duration/subtitle from secondary text runs.
fn apply_runs(it: &mut Item, rs: &[&Value]) {
    let mut parts: Vec<String> = vec![];
    for r in rs {
        let t = r["text"].as_str().unwrap_or("");
        let b = &r["navigationEndpoint"]["browseEndpoint"];
        match page_type(b) {
            Some("MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL" | "MUSIC_PAGE_TYPE_LIBRARY_ARTIST") if it.kind != ItemKind::Artist => {
                it.artists.push(Ref {
                    name: t.to_owned(),
                    id: b["browseId"].as_str().map(str::to_owned),
                })
            }
            Some("MUSIC_PAGE_TYPE_ALBUM") if it.album.is_none() && it.kind != ItemKind::Album => {
                it.album = Some(Ref {
                    name: t.to_owned(),
                    id: b["browseId"].as_str().map(str::to_owned),
                })
            }
            _ => {
                if it.duration_secs.is_none()
                    && let Some(d) = parse_duration(t)
                {
                    it.duration_secs = Some(d);
                }
            }
        }
        parts.push(t.to_owned());
    }
    // Join, dropping a trailing separator and the duration when it sits in its own column.
    it.subtitle = parts.concat().trim().trim_end_matches('•').trim().to_owned();
}

fn apply_menu(it: &mut Item, menu: &Value) {
    let m = &menu["menuRenderer"];
    if let Some(top) = m["topLevelButtons"].as_array() {
        for b in top {
            if let Some(s) = b["likeButtonRenderer"]["likeStatus"].as_str() {
                it.like_status = like_status(s);
            }
        }
    }
    if let Some(items) = m["items"].as_array() {
        for e in items {
            let t = &e["toggleMenuServiceItemRenderer"];
            let icon = t["defaultIcon"]["iconType"].as_str().unwrap_or("");
            if icon != "LIBRARY_ADD" && icon != "LIBRARY_SAVED" && icon != "LIBRARY_REMOVE" {
                continue;
            }
            let def = t["defaultServiceEndpoint"]["feedbackEndpoint"]["feedbackToken"].as_str();
            let tog = t["toggledServiceEndpoint"]["feedbackEndpoint"]["feedbackToken"].as_str();
            if let (Some(def), Some(tog)) = (def, tog) {
                // Default action is "add" when not in the library, "remove" when it is.
                let in_library = icon != "LIBRARY_ADD";
                let (add, remove) = if in_library { (tog, def) } else { (def, tog) };
                it.library = Some(LibraryToggle {
                    in_library,
                    add_token: add.to_owned(),
                    remove_token: remove.to_owned(),
                });
            }
        }
    }
}

pub fn like_status(s: &str) -> Option<LikeStatus> {
    match s {
        "LIKE" => Some(LikeStatus::Like),
        "DISLIKE" => Some(LikeStatus::Dislike),
        "INDIFFERENT" => Some(LikeStatus::Indifferent),
        _ => None,
    }
}

fn header(v: &Value) -> Option<Header> {
    let found = find_first(
        v,
        &[
            "musicResponsiveHeaderRenderer",
            "musicImmersiveHeaderRenderer",
            "musicVisualHeaderRenderer",
            "musicDetailHeaderRenderer",
            "musicEditablePlaylistDetailHeaderRenderer",
            "musicHeaderRenderer",
        ],
    )?;
    let (key, r) = found;
    if key == "musicEditablePlaylistDetailHeaderRenderer" {
        let mut h = header(&r["header"]).unwrap_or_default();
        h.editable = true;
        return Some(h);
    }
    let mut h = Header {
        title: text(&r["title"]).unwrap_or_default(),
        ..Default::default()
    };
    h.subtitle = text(&r["subtitle"]).unwrap_or_default();
    h.second_subtitle = text(&r["secondSubtitle"])
        .or_else(|| text(&r["monthlyListenerCount"]))
        .unwrap_or_default();
    h.description = text(&r["description"]["musicDescriptionShelfRenderer"]["description"]).or_else(|| text(&r["description"]));
    h.thumbnails = thumbnails(&r["thumbnail"]);
    if h.thumbnails.is_empty() {
        h.thumbnails = thumbnails(&r["foregroundThumbnail"]);
    }
    for run in runs(&r["straplineTextOne"]) {
        let b = &run["navigationEndpoint"]["browseEndpoint"];
        if page_type(b).is_some_and(|t| t.contains("ARTIST") || t.contains("USER_CHANNEL")) {
            h.artists.push(Ref {
                name: run["text"].as_str().unwrap_or("").to_owned(),
                id: b["browseId"].as_str().map(str::to_owned),
            });
        }
    }
    // Play button: album/playlist header buttons, or the artist's shuffle button.
    if let Some(btns) = r["buttons"].as_array() {
        for b in btns {
            if let Some(w) = watch_target(&b["musicPlayButtonRenderer"]["playNavigationEndpoint"]) {
                h.play.get_or_insert(w);
            }
        }
    }
    if h.play.is_none() {
        h.play = watch_target(&r["playButton"]["buttonRenderer"]["navigationEndpoint"]);
    }
    h.radio = watch_target(&r["startRadioButton"]["buttonRenderer"]["navigationEndpoint"]);
    Some(h)
}

/// Album tracks carry neither artist nor album: they are the header's.
fn inherit_from_header(p: &mut Page, h: &Header) {
    let album_playlist = h
        .play
        .as_ref()
        .and_then(|w| w.playlist_id.as_deref())
        .is_some_and(|id| id.starts_with("OLAK"));
    for s in p.sections.iter_mut().filter(|s| s.layout == Layout::List) {
        for it in s.items.iter_mut().filter(|i| i.video_id.is_some()) {
            if it.artists.is_empty() {
                it.artists = h.artists.clone();
            }
            if album_playlist && it.album.is_none() {
                it.album = Some(Ref {
                    name: h.title.clone(),
                    id: None,
                });
            }
            if it.thumbnails.is_empty() && album_playlist {
                it.thumbnails = h.thumbnails.clone();
            }
            if album_playlist && it.kind == ItemKind::Video {
                it.kind = ItemKind::Song;
            }
        }
    }
}

fn filter(r: &Value) -> Option<Filter> {
    let label = text(&r["text"])?;
    let nav = &r["navigationEndpoint"];
    let (params, browse_id) = if let Some(p) = nav["searchEndpoint"]["params"].as_str() {
        (p.to_owned(), None)
    } else {
        let b = &nav["browseEndpoint"];
        (b["params"].as_str()?.to_owned(), b["browseId"].as_str().map(str::to_owned))
    };
    Some(Filter {
        label,
        params,
        browse_id,
        selected: r["isSelected"].as_bool().unwrap_or(false),
    })
}

fn more_link(nav: &Value) -> Option<Item> {
    let b = &nav["browseEndpoint"];
    let id = b["browseId"].as_str()?;
    let mut it = Item::new(ItemKind::Link, "");
    it.browse_id = Some(id.to_owned());
    it.params = b["params"].as_str().map(str::to_owned);
    Some(it)
}

pub fn watch_target(nav: &Value) -> Option<WatchTarget> {
    let w = if nav["watchEndpoint"].is_object() {
        &nav["watchEndpoint"]
    } else {
        &nav["watchPlaylistEndpoint"]
    };
    let t = WatchTarget {
        video_id: w["videoId"].as_str().map(str::to_owned),
        playlist_id: w["playlistId"].as_str().map(str::to_owned),
        params: w["params"].as_str().map(str::to_owned),
    };
    (t.video_id.is_some() || t.playlist_id.is_some()).then_some(t)
}

fn shelf_continuation(r: &Value) -> Option<String> {
    next_continuation(&r["continuations"])
        .or_else(|| trailing_continuation(&r["contents"]))
        .or_else(|| trailing_continuation(&r["items"]))
}

/// `continuations: [{nextContinuationData|nextRadioContinuationData: {continuation}}]`.
/// Reload continuations (re-fetching the same thing) are ignored.
fn next_continuation(c: &Value) -> Option<String> {
    c.as_array()?.iter().find_map(|e| {
        e["nextContinuationData"]["continuation"]
            .as_str()
            .or_else(|| e["nextRadioContinuationData"]["continuation"].as_str())
            .map(str::to_owned)
    })
}

/// Newer style: a `continuationItemRenderer` as the last entry of a list.
fn trailing_continuation(list: &Value) -> Option<String> {
    let last = list.as_array()?.last()?;
    let ep = &last["continuationItemRenderer"]["continuationEndpoint"];
    ep["continuationCommand"]["token"].as_str().map(str::to_owned)
}

fn video_kind(nav: &Value) -> Option<ItemKind> {
    let t = nav["watchEndpoint"]["watchEndpointMusicSupportedConfigs"]["watchEndpointMusicConfig"]["musicVideoType"].as_str()?;
    Some(match t {
        "MUSIC_VIDEO_TYPE_ATV" => ItemKind::Song,
        "MUSIC_VIDEO_TYPE_PODCAST_EPISODE" => ItemKind::Episode,
        _ => ItemKind::Video,
    })
}

fn page_type(browse: &Value) -> Option<&str> {
    browse["browseEndpointContextSupportedConfigs"]["browseEndpointContextMusicConfig"]["pageType"].as_str()
}

fn page_kind(browse: &Value) -> Option<ItemKind> {
    browse["browseId"].as_str()?;
    Some(match page_type(browse).unwrap_or("") {
        "MUSIC_PAGE_TYPE_ALBUM" | "MUSIC_PAGE_TYPE_AUDIOBOOK" => ItemKind::Album,
        "MUSIC_PAGE_TYPE_PLAYLIST" => ItemKind::Playlist,
        "MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL" | "MUSIC_PAGE_TYPE_LIBRARY_ARTIST" => ItemKind::Artist,
        "MUSIC_PAGE_TYPE_PODCAST_SHOW_DETAIL_PAGE" => ItemKind::Podcast,
        "MUSIC_PAGE_TYPE_NON_MUSIC_AUDIO_TRACK_PAGE" => ItemKind::Episode,
        _ => ItemKind::Link,
    })
}

fn has_explicit_badge(badges: &Value) -> bool {
    badges.as_array().is_some_and(|a| {
        a.iter()
            .any(|b| b["musicInlineBadgeRenderer"]["icon"]["iconType"] == "MUSIC_EXPLICIT_BADGE")
    })
}

fn runs(v: &Value) -> Vec<&Value> {
    v["runs"].as_array().map(|a| a.iter().collect()).unwrap_or_default()
}

/// Text of a `{runs:[{text}]}` or `{simpleText}` value.
pub fn text(v: &Value) -> Option<String> {
    if let Some(s) = v["simpleText"].as_str() {
        return Some(s.to_owned());
    }
    let s: String = v["runs"].as_array()?.iter().filter_map(|r| r["text"].as_str()).collect();
    (!s.is_empty()).then_some(s)
}

/// Thumbnails under any of the usual wrappers, smallest first.
fn thumbnails(v: &Value) -> Vec<Thumbnail> {
    let list = [
        &v["musicThumbnailRenderer"]["thumbnail"]["thumbnails"],
        &v["thumbnails"],
        &v["croppedSquareThumbnailRenderer"]["thumbnail"]["thumbnails"],
        &v["thumbnail"]["thumbnails"],
    ]
    .into_iter()
    .find_map(|l| l.as_array());
    let mut out: Vec<Thumbnail> = list
        .map(|a| {
            a.iter()
                .filter_map(|t| {
                    Some(Thumbnail {
                        url: t["url"].as_str()?.to_owned(),
                        width: t["width"].as_u64().unwrap_or(0) as u32,
                        height: t["height"].as_u64().unwrap_or(0) as u32,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|t| t.width);
    out
}

/// "3:45" / "1:02:03" → seconds. Anything else (counts, years, words) → None.
pub fn parse_duration(s: &str) -> Option<u32> {
    let s = s.trim();
    let parts: Vec<&str> = s.split(':').collect();
    if !(2..=3).contains(&parts.len()) || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    if parts[1..].iter().any(|p| p.len() != 2) {
        return None;
    }
    parts.iter().try_fold(0u32, |acc, p| Some(acc * 60 + p.parse::<u32>().ok()?))
}

fn find_first<'a>(v: &'a Value, keys: &[&'static str]) -> Option<(&'static str, &'a Value)> {
    fn go<'a>(v: &'a Value, keys: &[&'static str], depth: u32) -> Option<(&'static str, &'a Value)> {
        if depth > 12 {
            return None;
        }
        match v {
            Value::Object(m) => {
                for k in keys {
                    if let Some(r) = m.get(*k) {
                        return Some((*k, r));
                    }
                }
                m.iter()
                    .filter(|(k, _)| k.as_str() != "frameworkUpdates" && k.as_str() != "responseContext")
                    .find_map(|(_, c)| go(c, keys, depth + 1))
            }
            Value::Array(a) => a.iter().find_map(|c| go(c, keys, depth + 1)),
            _ => None,
        }
    }
    go(v, keys, 0)
}

/// The account header of `account/account_menu`.
pub fn account(v: &Value, premium: bool) -> Option<Account> {
    let (_, h) = find_first(v, &["activeAccountHeaderRenderer"])?;
    Some(Account {
        name: text(&h["accountName"])?,
        handle: text(&h["channelHandle"]),
        photo: thumbnails(&h["accountPhoto"]),
        premium,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Value {
        serde_json::json!({ "musicResponsiveListItemRenderer": {
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": id }] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Artist" }] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Album" }] } } }
            ],
            "playlistItemData": { "videoId": id }
        }})
    }

    #[test]
    fn album_row_with_play_button_is_album() {
        let r = serde_json::json!({
            "flexColumns": [{ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Etazhi" }] } } }],
            "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREb_x", "browseEndpointContextSupportedConfigs":
                { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ALBUM" } } } },
            "overlay": { "musicItemThumbnailOverlayRenderer": { "content": { "musicPlayButtonRenderer": { "playNavigationEndpoint":
                { "watchEndpoint": { "videoId": "v1", "playlistId": "OLAK5uy_x" } } } } } }
        });
        let it = list_item(&r).unwrap();
        assert_eq!((it.kind, it.video_id.as_deref(), it.playlist_id.as_deref()), (ItemKind::Album, None, Some("OLAK5uy_x")));
    }

    #[test]
    fn loose_items_join_header_shelf() {
        let v = serde_json::json!({ "contents": { "sectionListRenderer": { "contents": [
            { "musicShelfRenderer": { "title": { "runs": [{ "text": "Songs" }] }, "contents": [song("a")] } },
            { "itemSectionRenderer": { "contents": [{ "musicShelfRenderer": { "title": { "runs": [{ "text": "More results" }] } } }] } },
            { "itemSectionRenderer": { "contents": [song("b")] } },
            { "itemSectionRenderer": { "contents": [song("c")] } },
        ]}}});
        let p = page(&v);
        let got: Vec<(Option<&str>, Vec<&str>)> = p
            .sections
            .iter()
            .map(|s| (s.title.as_deref(), s.items.iter().map(|i| i.title.as_str()).collect()))
            .collect();
        assert_eq!(got, vec![(Some("Songs"), vec!["a"]), (Some("More results"), vec!["b", "c"])]);
        assert_eq!(p.sections[1].items[0].subtitle, "Artist • Album");
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("3:45"), Some(225));
        assert_eq!(parse_duration("1:02:03"), Some(3723));
        assert_eq!(parse_duration("2013"), None);
        assert_eq!(parse_duration("3:4"), None);
        assert_eq!(parse_duration("1,2 εκ."), None);
    }

    #[test]
    fn account_header() {
        let v = serde_json::json!({"actions": [{"openPopupAction": {"popup": {"multiPageMenuRenderer": {"header": {"activeAccountHeaderRenderer": {
            "accountName": {"runs": [{"text": "Jo"}]}, "channelHandle": {"runs": [{"text": "@jo"}]},
            "accountPhoto": {"thumbnails": [{"url": "https://x/p.jpg", "width": 88, "height": 88}]}}}}}}}]});
        let a = account(&v, true).unwrap();
        assert_eq!((a.name.as_str(), a.handle.as_deref(), a.premium, a.photo.len()), ("Jo", Some("@jo"), true, 1));
    }
}
