use crate::{AppState, commands::CmdError};
use auris_core::parse::text;
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
pub struct Lyrics {
    lines: Vec<Line>,
    source: Option<String>,
}
#[derive(Serialize)]
struct Line {
    start: Option<f64>,
    text: String,
}

fn endpoint(next: &Value) -> Option<&str> {
    next.pointer("/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs")?
        .as_array()?
        .iter()
        .map(|tab| &tab["tabRenderer"])
        .filter(|tab| tab["unselectable"] != true)
        .filter_map(|tab| tab["endpoint"]["browseEndpoint"]["browseId"].as_str())
        .find(|id| id.starts_with("MPLY"))
}

fn parse(v: &Value) -> Option<Lyrics> {
    if let Some(data) = v.pointer("/contents/elementRenderer/newElement/type/componentType/model/timedLyricsModel/lyricsData") {
        let mut lines = Vec::new();
        for row in data["timedLyricsData"].as_array().into_iter().flatten() {
            let ms = &row["cueRange"]["startTimeMilliseconds"];
            let start = ms.as_u64().or_else(|| ms.as_str()?.parse().ok()).map(|n| n as f64 / 1000.);
            if let Some(s) = row["lyricLine"].as_str() {
                lines.push(Line { start, text: s.to_owned() });
            }
        }
        if !lines.is_empty() {
            return Some(Lyrics {
                lines,
                source: data["sourceMessage"].as_str().map(str::to_owned),
            });
        }
    }
    for section in v.pointer("/contents/sectionListRenderer/contents")?.as_array()? {
        let shelf = &section["musicDescriptionShelfRenderer"];
        if let Some(body) = text(&shelf["description"]).filter(|s| !s.trim().is_empty()) {
            let lines = body
                .lines()
                .map(|s| Line {
                    start: None,
                    text: s.to_owned(),
                })
                .collect();
            return Some(Lyrics {
                lines,
                source: text(&shelf["footer"]),
            });
        }
    }
    None
}

#[tauri::command]
pub async fn lyrics(st: tauri::State<'_, AppState>, video_id: String) -> Result<Option<Lyrics>, CmdError> {
    if video_id.len() != 11 || !video_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Ok(None);
    }
    let primary = youtube(&st.api, &video_id).await;
    if primary
        .as_ref()
        .ok()
        .and_then(Option::as_ref)
        .is_some_and(|l| !l.lines.is_empty() && l.lines.iter().all(|r| r.start.is_some()) && l.lines.windows(2).all(|p| p[0].start <= p[1].start))
    {
        return primary;
    }
    let player = st.player.state.borrow().clone();
    if let Some(track) = player.track.filter(|t| t.video_id == video_id) {
        if let (Some(a), Some(seconds)) = (track.artists.first(), track.duration_secs.map(f64::from).or(player.duration)) {
            if !a.name.trim().is_empty() && !track.title.trim().is_empty() && seconds > 0. {
                if let Some(results) = auris_core::pages::lrclib(&track.title, &a.name).await {
                    if let Some(found) = matching(&results, &track.title, &a.name, seconds) {
                        return Ok(Some(found));
                    }
                }
            }
        }
    }
    primary
}

fn matching(results: &Value, title: &str, artist: &str, duration: f64) -> Option<Lyrics> {
    let norm = |s: &str| s.trim().to_lowercase();
    results.as_array()?.iter().find_map(|r| {
        let artists = norm(r["artistName"].as_str()?);
        let name = norm(artist);
        if norm(r["trackName"].as_str()?) != norm(title)
            || !(artists == name
                || artists
                    .strip_prefix(&name)
                    .is_some_and(|tail| [", ", " & ", " и ", " feat. ", " / "].iter().any(|sep| tail.starts_with(sep))))
            || (r["duration"].as_f64()? - duration).abs() > 2.
        {
            return None;
        }
        let mut lines = Vec::new();
        for row in r["syncedLyrics"].as_str()?.lines() {
            let Some((stamp, body)) = row.strip_prefix('[').and_then(|r| r.split_once(']')) else {
                continue;
            };
            let Some((m, s)) = stamp.split_once(':') else { continue };
            let (Ok(m), Ok(s)) = (m.parse::<u32>(), s.parse::<f64>()) else {
                continue;
            };
            let start = m as f64 * 60. + s;
            if !(0.0..60.0).contains(&s) || start > duration + 2. || body.trim().is_empty() {
                continue;
            }
            lines.push(Line {
                start: Some(start),
                text: body.trim().to_owned(),
            });
        }
        if lines.len() < 2 || !lines.windows(2).all(|pair| pair[0].start <= pair[1].start) {
            return None;
        }
        Some(Lyrics {
            lines,
            source: Some("LRCLIB".to_owned()),
        })
    })
}

async fn youtube(api: &auris_core::innertube::Api, video_id: &str) -> Result<Option<Lyrics>, CmdError> {
    let next = api.next(Some(video_id), None, None).await?;
    let Some(id) = endpoint(&next).map(str::to_owned) else { return Ok(None) };
    drop(next);
    if let Some(response) = auris_core::pages::timed_lyrics(&id).await {
        if let Some(lyrics) = parse(&response) {
            return Ok(Some(lyrics));
        }
    }
    Ok(parse(&api.browse(&id, None).await?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn plain() {
        let v = json!({"contents":{"sectionListRenderer":{"contents":[{"musicDescriptionShelfRenderer":{"description":{"runs":[{"text":"a\n\nb"}]},"footer":{"simpleText":"credit"}}}]}}});
        let l = parse(&v).unwrap();
        assert_eq!(l.lines.len(), 3);
        assert_eq!(l.source.as_deref(), Some("credit"));
        assert!(parse(&Value::Null).is_none());
    }
    #[test]
    fn synced() {
        let mut v = json!({});
        v["contents"]["elementRenderer"]["newElement"]["type"]["componentType"]["model"]["timedLyricsModel"]["lyricsData"] =
            json!({"timedLyricsData":[{"lyricLine":"a","cueRange":{"startTimeMilliseconds":"1250"}}]});
        assert_eq!(parse(&v).unwrap().lines[0].start, Some(1.25));
    }

    #[tokio::test]
    #[ignore = "live YouTube Music catalog check"]
    async fn live_cues() {
        use auris_core::{innertube::Api, store::Paths};
        let root = std::env::temp_dir().join(format!("auris-lyrics-test-{}", std::process::id()));
        let paths = Paths::under(&root);
        paths.ensure().unwrap();
        let api = Api::new(&paths, None).unwrap();
        let next = api.next(Some("4D7u5KF7SP8"), None, None).await.unwrap();
        let id = endpoint(&next).unwrap();
        let result = auris_core::pages::timed_lyrics(id).await.unwrap();
        let lyrics = parse(&result).unwrap();
        let times: Vec<_> = lyrics.lines.iter().filter_map(|line| line.start).collect();
        println!("{} rows, {} cues", lyrics.lines.len(), times.len());
        assert!(times.len() > 10 && times.len() == lyrics.lines.len());
        assert!(times.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn fallback_requires_recording_match() {
        let rows = json!([{"artistName":"One & Two","trackName":"Test","duration":90,"syncedLyrics":"[00:02.30]One\n[00:04.25]Two"}]);
        assert_eq!(matching(&rows, "Test", "One", 89.).unwrap().lines[1].start, Some(4.25));
        assert!(matching(&rows, "Test", "Other", 90.).is_none());
        assert!(matching(&rows, "Test", "One", 95.).is_none());
        assert!(matching(&rows, "Test", "On", 90.).is_none());
    }
}
