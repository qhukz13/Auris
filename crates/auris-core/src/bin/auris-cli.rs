//! Developer CLI for auris-core (no GUI). Uses the stored session when AURIS_DEV_SESSION=1.
//! Never commit output produced with a session.
//!
//!   auris-cli page search QUERY [PARAMS]     parsed Page as JSON
//!   auris-cli page browse ID [PARAMS]
//!   auris-cli page next VIDEO_ID [PLAYLIST_ID] [PARAMS]
//!   auris-cli raw  search|browse|next|player ...   raw InnerTube JSON
//!   auris-cli resolve VIDEO_ID               signed-in stream (URL not printed)
//!   auris-cli solve-check [VIDEO_ID]          anonymous end-to-end solver check
use std::time::{Duration, Instant};

use auris_core::innertube::Api;
use auris_core::resolver::Resolver;
use auris_core::solver::{self, Request, Solver};
use auris_core::store::{Paths, SessionStore};
use auris_core::{Result, parse};

#[tokio::main]
async fn main() -> Result<()> {
    solver::maybe_run_child();
    let a: Vec<String> = std::env::args().skip(1).collect();
    let o = |i: usize| a.get(i).map(String::as_str);
    let paths = Paths::from_env();
    let session = if std::env::var("AURIS_DEV_SESSION").is_ok() {
        SessionStore::new(&paths).load().await?.map(|(s, _)| s)
    } else {
        None
    };
    let scratch = Paths::under(&std::env::temp_dir().join(format!("auris-cli-{}", if session.is_some() { "signed" } else { "anon" })));
    scratch.ensure()?;
    let api = Api::new(&scratch, session)?;
    let raw = |v: serde_json::Value| println!("{}", serde_json::to_string(&v).unwrap());
    match (o(0).unwrap_or(""), o(1).unwrap_or("")) {
        (mode @ ("page" | "raw"), what) => {
            let v = match what {
                "search" => api.search(&a[2], o(3)).await?,
                "browse" => api.browse(&a[2], o(3)).await?,
                "cont" => api.browse_continuation(&a[2]).await?,
                "next" => api.next(o(2), o(3), o(4)).await?,
                "player" => api.player(&a[2], None).await?,
                _ => panic!("unknown request"),
            };
            if mode == "raw" {
                raw(v)
            } else {
                println!("{}", serde_json::to_string_pretty(&parse::page(&v)).unwrap())
            }
        }
        ("account", _) => {
            let a = auris_core::pages::account(&api).await?;
            println!("name={:?} premium={} photo={}", a.name, a.premium, !a.photo.is_empty());
        }
        ("resolve", vid) => {
            let r = Resolver::new(api, Solver::current_exe()?, &scratch);
            let t = Instant::now();
            r.warm_up().await?;
            eprintln!("warm-up {:?}", t.elapsed());
            let t = Instant::now();
            let s = r.resolve(vid).await?;
            eprintln!(
                "resolved itag {} {} {} kbps, {:?} bytes, loudness {:?} dB, tracking {} in {:?}",
                s.itag,
                s.mime,
                s.bitrate / 1000,
                s.content_length,
                s.loudness_db,
                s.tracking.is_some(),
                t.elapsed()
            );
            if std::env::var("AURIS_PRINT_URL").is_ok() {
                println!("{}", s.url);
            }
        }
        ("solve-check", vid) => solve_check(&api, &scratch, if vid.is_empty() { "4D7u5KF7SP8" } else { vid }).await?,
        _ => eprintln!("see source for usage"),
    }
    Ok(())
}

/// Anonymous: current player → preprocess (child) → solve a WEB_REMIX URL's challenges
/// (child) → ranged GET must return 206.
async fn solve_check(api: &Api, paths: &Paths, vid: &str) -> Result<()> {
    let cfg = api.config().await?;
    let id = cfg.player_id().expect("player id");
    let dir = paths.cache.join("player");
    std::fs::create_dir_all(&dir)?;
    let (raw, pre) = solver::player_cache_paths(&dir, id);
    let js = api
        .http()
        .get(format!("https://music.youtube.com{}", cfg.js_url.as_deref().unwrap()))
        .send()
        .await?
        .text()
        .await?;
    let sts = solver::signature_timestamp(&js).expect("sts");
    std::fs::write(&raw, js)?;
    let s = Solver::current_exe()?;
    let t = Instant::now();
    s.solve(
        &Request {
            player: raw,
            preprocessed: false,
            save_preprocessed: Some(pre.clone()),
            n: vec![],
            sig: vec![],
        },
        Duration::from_secs(90),
    )
    .await?;
    eprintln!("cold preprocess {:?}", t.elapsed());
    let resp = api.player(vid, Some(sts)).await?;
    let f = resp["streamingData"]["adaptiveFormats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["itag"] == 251)
        .unwrap()
        .clone();
    let sc: std::collections::HashMap<String, String> = url::form_urlencoded::parse(f["signatureCipher"].as_str().unwrap_or("").as_bytes())
        .into_owned()
        .collect();
    let base = f["url"].as_str().map(str::to_owned).or(sc.get("url").cloned()).unwrap();
    let mut u = url::Url::parse(&base).unwrap();
    let n = u.query_pairs().find(|(k, _)| k == "n").map(|(_, v)| v.into_owned()).unwrap();
    let t = Instant::now();
    let out = s
        .solve(
            &Request {
                player: pre,
                preprocessed: true,
                save_preprocessed: None,
                n: vec![n.clone()],
                sig: sc.get("s").cloned().into_iter().collect(),
            },
            Duration::from_secs(20),
        )
        .await?;
    eprintln!("solve {:?}", t.elapsed());
    let mut q: Vec<(String, String)> = u.query_pairs().into_owned().filter(|(k, _)| k != "n").collect();
    q.push(("n".into(), out.n[&n].clone()));
    if let Some(s) = sc.get("s") {
        q.push((sc.get("sp").cloned().unwrap_or("signature".into()), out.sig[s].clone()));
    }
    u.query_pairs_mut().clear().extend_pairs(q);
    let st = api.http().get(u.as_str()).header("Range", "bytes=0-65535").send().await?.status();
    eprintln!("ranged GET: {st}");
    assert_eq!(st.as_u16(), 206);
    Ok(())
}
