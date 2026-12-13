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
    let next = st.api.next(Some(&video_id), None, None).await?;
    let Some(id) = endpoint(&next).map(str::to_owned) else { return Ok(None) };
    drop(next);
    Ok(parse(&st.api.browse(&id, None).await?))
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
}
