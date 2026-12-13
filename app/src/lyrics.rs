use crate::{AppState, commands::CmdError};
use auris_core::parse::text;
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lyrics {
    result_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    alternative: Option<Vec<Line>>,
    instrumental: bool,
    lines: Vec<Line>,
    source: Option<String>,
}
#[derive(Serialize)]
struct Word {
    text: String,
    start: f64,
    end: Option<f64>,
}
#[derive(Default, Serialize)]
struct Line {
    end: Option<f64>,
    words: Vec<Word>,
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
                let e = &row["cueRange"]["endTimeMilliseconds"];
                let end = e
                    .as_u64()
                    .or_else(|| e.as_str()?.parse().ok())
                    .map(|n| n as f64 / 1000.)
                    .filter(|n| Some(*n) > start);
                lines.push(Line {
                    start,
                    end,
                    text: s.to_owned(),
                    words: vec![],
                });
            }
        }
        if !lines.is_empty() {
            return Some(Lyrics {
                result_id: None,
                alternative: None,
                instrumental: false,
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
                    ..Default::default()
                })
                .collect();
            return Some(Lyrics {
                result_id: None,
                alternative: None,
                instrumental: false,
                lines,
                source: text(&shelf["footer"]),
            });
        }
    }
    None
}

#[tauri::command]
pub async fn lyrics(st: tauri::State<'_, AppState>, video_id: String, provider: Option<String>) -> Result<Option<Lyrics>, CmdError> {
    let mut rx = st.player.state.clone();
    let player = rx.borrow_and_update().clone();
    let Some(t) = player.track.filter(|t| t.video_id == video_id) else {
        return Ok(None);
    };
    let duration = t.duration_secs.map(f64::from).or(player.duration);
    let lookup = async {
        if provider.as_deref() != Some("LRCLIB") {
            return youtube(&st.api, &video_id).await;
        }
        let (Some(a), Some(seconds)) = (t.artists.first(), duration) else {
            return Ok(None);
        };
        if a.name.trim().is_empty() || t.title.trim().is_empty() || seconds <= 0. {
            return Ok(None);
        }
        Ok(catalog(&t.title, &a.name, seconds, t.album.as_ref().map(|a| a.name.as_str())).await?)
    };
    tokio::select! {
        result = tokio::time::timeout(std::time::Duration::from_secs(10), lookup) => {
            result.unwrap_or_else(|_| Err(auris_core::Error::Network("Lyrics timed out".into()).into()))
        },
        // Cancellation must not create a negative cache entry for a quick skip back.
        _ = rx.wait_for(|p| p.track.as_ref().is_none_or(|t| t.video_id != video_id)) => {
            Err(auris_core::Error::Network("Lyrics request superseded".into()).into())
        },
    }
}

fn base_title(title: &str) -> Option<&str> {
    let (base, credit) = title.strip_suffix(')')?.rsplit_once(" (")?;
    let c = credit.to_lowercase();
    (["feat. ", "feat ", "ft. ", "συμμετέχει: ", "при уч. "]
        .iter()
        .any(|tag| c.starts_with(tag))
        && version(credit).is_empty()
        && !base.is_empty())
    .then_some(base)
}

async fn catalog(title: &str, artist: &str, duration: f64, album: Option<&str>) -> Result<Option<Lyrics>, CmdError> {
    let rows = auris_core::pages::lrclib(title, artist)
        .await
        .ok_or_else(|| auris_core::Error::Network("LRCLIB unavailable".into()))?;
    let hit = matching(&rows, title, artist, duration, album);
    if hit.as_ref().is_some_and(|l| l.instrumental || l.lines.iter().any(|r| r.start.is_some())) {
        return Ok(hit);
    }
    if let (Some(base), Some(release)) = (base_title(title), album.filter(|s| !s.is_empty())) {
        if let Some(mut rows) = auris_core::pages::lrclib(base, artist).await {
            if let Some(list) = rows.as_array_mut() {
                list.retain(|v| v["albumName"].as_str().is_some_and(|a| norm(a) == norm(release)))
            }
            return Ok(matching(&rows, base, artist, duration, album).or(hit));
        }
    }
    Ok(hit)
}

fn norm(s: &str) -> String {
    icu_normalizer::ComposingNormalizer::new_nfkc()
        .normalize(s)
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn version(s: &str) -> Vec<&'static str> {
    let normalized = norm(s);
    [
        "live",
        "remix",
        "remaster",
        "speedup",
        "spedup",
        "slowed",
        "instrumental",
        "acoustic",
        "drumless",
        "karaoke",
        "cover",
        "radioedit",
        "nightcore",
        "демо",
        "концерт",
    ]
    .into_iter()
    .filter(|v| normalized.contains(v))
    .collect()
}

#[derive(serde::Deserialize)]
struct Document {
    lines: Vec<Span>,
}
#[derive(serde::Deserialize)]
struct Span {
    text: String,
    start_ms: u64,
    end_ms: Option<u64>,
    words: Option<Vec<Span>>,
}

fn word_lines(raw: &str, duration: f64) -> Option<Vec<Line>> {
    if raw.len() > 262144 || raw.lines().any(|s| s.trim_start().starts_with(['&', '*', '!'])) {
        return None;
    }
    let doc: Document = serde_yaml_ng::from_str(raw).ok()?;
    if !(2..=2000).contains(&doc.lines.len()) {
        return None;
    }
    let mut output = vec![];
    for span in doc.lines {
        let start = span.start_ms as f64 / 1000.;
        let end = span.end_ms.filter(|n| *n > span.start_ms).map(|v| v as f64 / 1000.);
        if start > duration + 2. {
            return None;
        }
        let mut words: Vec<Word> = span
            .words
            .unwrap_or_default()
            .into_iter()
            .map(|w| Word {
                text: w.text,
                start: w.start_ms as f64 / 1000.,
                end: w.end_ms.map(|n| n as f64 / 1000.),
            })
            .collect();
        let joined = words.iter().map(|w| w.text.as_str()).collect::<String>();
        if words.len() > 256
            || norm(&joined) != norm(&span.text)
            || words.windows(2).any(|w| w[0].start > w[1].start)
            || words
                .iter()
                .any(|w| w.start < start || w.start > end.unwrap_or(duration + 2.) || w.end.is_some_and(|e| e < w.start))
        {
            words.clear()
        }
        output.push(Line {
            start: Some(start),
            end,
            text: span.text,
            words,
        });
    }
    (output.windows(2).all(|p| p[0].start <= p[1].start) && output.iter().any(|l| !l.words.is_empty())).then_some(output)
}

fn usable(lines: &[Line]) -> bool {
    (2..=2000).contains(&lines.len())
        && lines.iter().filter(|l| !l.text.trim().is_empty()).take(2).count() == 2
        && lines[0].start < lines[lines.len() - 1].start
}

fn matching(results: &Value, title: &str, artist: &str, duration: f64, album: Option<&str>) -> Option<Lyrics> {
    let mut ranked = Vec::new();
    for r in results.as_array()?.iter().take(30) {
        let (Some(name), Some(artist_name), Some(length)) = (r["trackName"].as_str(), r["artistName"].as_str(), r["duration"].as_f64()) else {
            continue;
        };
        let artists = artist_name.to_lowercase();
        let release = r["albumName"].as_str().unwrap_or("");
        let same_album = album.is_some_and(|a| !a.is_empty() && norm(a) == norm(release));
        if norm(name) != norm(title)
            || (length - duration).abs() > 2.
            || !(norm(artist_name) == norm(artist)
                || artists
                    .strip_prefix(&artist.to_lowercase())
                    .is_some_and(|tail| [", ", " & ", " и ", " feat. ", " / "].iter().any(|s| tail.starts_with(s))))
            || (!same_album && version(release) != version(album.unwrap_or("")))
        {
            continue;
        }
        let album_family = album.is_some_and(|a| !a.is_empty() && norm(release).strip_prefix(&norm(a)).is_some_and(|tail| tail.starts_with("cd")));
        ranked.push((same_album, album_family, r["hasWordSync"] == true, (length - duration).abs(), r));
    }
    ranked.sort_by(|a, b| (b.0, b.1, b.2).cmp(&(a.0, a.1, a.2)).then_with(|| a.3.total_cmp(&b.3)));
    let mut plain = None;
    for (_, _, _, _, row) in ranked.into_iter().take(8) {
        let source = Some(format!("LRCLIB · {}", row["albumName"].as_str().unwrap_or("")));
        let key = row["id"].as_u64().map(|i| i.to_string());
        let mut lines = Vec::new();
        if let Some(raw) = row["syncedLyrics"].as_str().filter(|s| s.len() <= 131072) {
            let mut offset = 0.;
            let mut text_bytes = 0usize;
            for row in raw.lines() {
                let mut rest = row.trim();
                let mut stamps = Vec::new();
                while let Some((stamp, body)) = rest.strip_prefix('[').and_then(|s| s.split_once(']')) {
                    rest = body;
                    let Some((m, s)) = stamp.split_once(':') else { continue };
                    if m.eq_ignore_ascii_case("offset") {
                        offset = s.trim().parse::<i32>().unwrap_or(0) as f64 / 1000.;
                        continue;
                    }
                    let (Ok(m), Ok(s)) = (m.parse::<u32>(), s.parse::<f64>()) else {
                        continue;
                    };
                    let start = m as f64 * 60. + s;
                    if (0.0..60.).contains(&s) && start <= duration + 2. {
                        stamps.push(start)
                    }
                }
                text_bytes += rest.len() * stamps.len();
                if text_bytes > 262144 || lines.len() + stamps.len() > 2000 {
                    lines.clear();
                    break;
                }
                for start in stamps {
                    lines.push(Line {
                        start: Some(start),
                        text: rest.trim().to_owned(),
                        ..Default::default()
                    })
                }
            }
            for l in &mut lines {
                l.start = l.start.map(|t| (t - offset).max(0.))
            }
            lines.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap());
        }
        // LyricsFile and LRC can describe different masters, even under one ID.
        let mut alternative = None;
        if let Some(words) = row["lyricsfile"]
            .as_str()
            .filter(|_| row["hasWordSync"] == true)
            .and_then(|s| word_lines(s, duration))
        {
            if words.len() * 2 >= lines.len() && usable(&words) {
                if usable(&lines) {
                    alternative = Some(lines);
                }
                lines = words
            }
        }
        if usable(&lines) {
            return Some(Lyrics {
                lines,
                source,
                result_id: key,
                alternative,
                instrumental: false,
            });
        }
        if plain.is_none() {
            let instrumental = row["instrumental"] == true;
            let lines: Vec<_> = row["plainLyrics"]
                .as_str()
                .unwrap_or("")
                .lines()
                .take(2000)
                .map(|s| Line {
                    text: s.to_owned(),
                    ..Default::default()
                })
                .collect();
            if !lines.is_empty() || instrumental {
                plain = Some(Lyrics {
                    lines,
                    source,
                    result_id: key,
                    alternative: None,
                    instrumental,
                })
            }
        }
    }
    plain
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
    fn american_idiot_release_and_cues() {
        let rows = json!([
            {"id":7599568,"trackName":"American Idiot","artistName":"Green Day","duration":175,"albumName":"Drumless","syncedLyrics":"[00:18.01]a\n[00:23.22]b"},
            {"id":5086785,"trackName":"American Idiot","artistName":"Green Day","duration":176,"albumName":"American Idiot (CD1)","syncedLyrics":"[00:15.67]a\n[00:20.70]b"}
        ]);
        let l = matching(&rows, "American Idiot", "Green Day", 175., Some("American Idiot")).unwrap();
        assert_eq!(l.result_id.as_deref(), Some("5086785"));
        assert_eq!(l.lines[0].start, Some(15.67));
        assert!(matching(&rows, "American Idiot (Live)", "Green Day", 175., None).is_none());
        let mut v = json!({});
        v["contents"]["elementRenderer"]["newElement"]["type"]["componentType"]["model"]["timedLyricsModel"]["lyricsData"] =
            json!({"timedLyricsData":[{"lyricLine":"x","cueRange":{"startTimeMilliseconds":"12890","endTimeMilliseconds":17800}}]});
        let cue = &parse(&v).unwrap().lines[0];
        assert_eq!((cue.start, cue.end), (Some(12.89), Some(17.8)));
    }

    #[test]
    fn words_are_validated_and_plain_survives_bad_timing() {
        let yaml =
            "lines:\n- {start_ms: 100, end_ms: 600, text: abc, words: [{start_ms: 120, end_ms: 599, text: abc}]}\n- {start_ms: 700, text: def}";
        let lines = word_lines(yaml, 10.).unwrap();
        assert_eq!(lines[0].words[0].end, Some(0.599));
        assert!(word_lines(&yaml.replace("599", "99"), 10.).is_none());
        let mut rows = json!([{"trackName":"Ｘ","artistName":"Група","duration":90,"syncedLyrics":"[00:60]a\n[00:91]b","plainLyrics":"a\nb"}]);
        let get = |rows: &Value| matching(rows, "X", "група", 90., None).unwrap();
        assert_eq!(get(&rows).lines[0].start, None);
        rows[0]["syncedLyrics"] = json!("[offset:250]\n[00:01][00:03]a");
        assert_eq!(get(&rows).lines[1].start, Some(2.75));
        rows[0]["lyricsfile"] = json!(yaml);
        rows[0]["hasWordSync"] = json!(true);
        let both = get(&rows);
        assert_eq!(both.lines[0].start, Some(0.1));
        assert_eq!(both.alternative.unwrap()[0].start, Some(0.75));
        assert_eq!(base_title("X (feat. Y)"), Some("X"));
        assert_eq!(base_title("X (feat. Y remix)"), None);
    }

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
        assert_eq!(matching(&rows, "Test", "One", 89., None).unwrap().lines[1].start, Some(4.25));
        assert!(matching(&rows, "Test", "Other", 90., None).is_none());
        assert!(matching(&rows, "Test", "One", 95., None).is_none());
        assert!(matching(&rows, "Test", "On", 90., None).is_none());
    }
}

#[tokio::test]
#[ignore = "manual public catalog audit; sends title and primary artist to LRCLIB"]
async fn public_catalog() {
    use auris_core::{innertube::Api, store::Paths};
    use std::time::{Duration, Instant};
    let paths = Paths::under(&std::env::temp_dir().join(format!("auris-public-{}", std::process::id())));
    paths.ensure().unwrap();
    let api = Api::new(&paths, None).unwrap();
    for id in include_str!("../../ui/tests/public-ids.txt").lines() {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let Ok(next) = api.next(Some(id), None, None).await else {
            println!("SKIP {id}");
            continue;
        };
        let p = auris_core::parse::page(&next);
        let Some(t) = p.sections.iter().flat_map(|s| &s.items).find(|i| i.video_id.as_deref() == Some(id)) else {
            println!("SKIP {id}");
            continue;
        };
        let (Some(a), Some(d)) = (t.artists.first(), t.duration_secs) else {
            println!("SKIP {id}");
            continue;
        };
        let start = Instant::now();
        let Ok(result) = catalog(&t.title, &a.name, d as f64, t.album.as_ref().map(|a| a.name.as_str())).await else {
            println!("FAIL {id}");
            continue;
        };
        let kind = match result {
            None => "missing",
            Some(ref l) if l.instrumental => "instrumental",
            Some(ref l) if l.lines.iter().any(|r| !r.words.is_empty()) => "word",
            Some(ref l) if l.lines.iter().any(|r| r.start.is_some()) => "line",
            _ => "plain",
        };
        println!("ROW {id} {kind} {} {:?}", start.elapsed().as_millis(), result.and_then(|l| l.result_id));
    }
}
