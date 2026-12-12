//! Phase 0 prototype: resolve a playable YouTube Music audio URL natively.
//! 1) WEB_REMIX /player + EJS challenge solver in embedded QuickJS (the Premium path)
//! 2) ANDROID_VR /player (anonymous, no JS)
//! Validates each URL with a ranged GET. Anonymous here; the signed-in path is
//! validated after login.
use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};
use std::time::Instant;

const UA: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";
const VR_UA: &str = "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip";

fn rss_mb() -> f64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    let l = s.lines().find(|l| l.starts_with("VmRSS")).unwrap();
    l.split_whitespace().nth(1).unwrap().parse::<f64>().unwrap() / 1024.0
}

fn cap<'a>(re: &str, s: &'a str) -> Option<&'a str> {
    regex::Regex::new(re).unwrap().captures(s).and_then(|c| c.get(1)).map(|m| m.as_str())
}

fn solve(player: Value, n: &str, sig: Option<&str>) -> Result<Value> {
    let lib = include_str!("../../../../crates/auris-core/ejs/lib.min.js");
    let core = include_str!("../../../../crates/auris-core/ejs/core.min.js");
    let mut reqs = vec![json!({"type":"n","challenges":[n]})];
    if let Some(s) = sig {
        reqs.push(json!({"type":"sig","challenges":[s]}));
    }
    let mut data = player;
    data["requests"] = json!(reqs);
    let script = format!(
        "{lib}\nfunction require(name){{const r=(lib?.lib??lib)[name];if(!r)throw `Missing library: ${{name}}`;return r;}}\n\
         if(typeof structuredClone!=='function'){{globalThis.structuredClone=x=>JSON.parse(JSON.stringify(x));}}\n\
         {core}\nJSON.stringify(jsc.default({data}));"
    );
    let rt = rquickjs::Runtime::new()?;
    rt.set_max_stack_size(4 << 20);
    let ctx = rquickjs::Context::full(&rt)?;
    let out: String = ctx.with(|c| {
        c.eval::<String, _>(script).map_err(|e| {
            let ex = c.catch();
            anyhow!("{e}: {ex:?}")
        })
    })?;
    let mu = rt.memory_usage();
    eprintln!("   quickjs malloc_size {:.1} MB", mu.malloc_size as f64 / 1048576.0);
    Ok(serde_json::from_str(&out)?)
}

async fn check(http: &reqwest::Client, url: &str, ua: &str) -> Result<String> {
    let r = http.get(url).header("User-Agent", ua).header("Range", "bytes=0-65535").send().await?;
    let status = r.status();
    let len = r.bytes().await.map(|b| b.len()).unwrap_or(0);
    Ok(format!("{status} ({len} bytes)"))
}

fn cookie() -> Option<String> {
    std::env::var("AURIS_COOKIE_FILE").ok().map(|f| std::fs::read_to_string(f).unwrap().trim().to_string())
}

fn auth(rb: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    let Some(c) = cookie() else { return rb.header("Cookie", "SOCS=CAI") };
    let sapisid = c.split("; ").find_map(|kv| kv.strip_prefix("SAPISID=")).unwrap().to_string();
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    use sha1::Digest;
    let h = hex::encode(sha1::Sha1::digest(format!("{ts} {sapisid} https://music.youtube.com")));
    rb.header("Cookie", c).header("Authorization", format!("SAPISIDHASH {ts}_{h}"))
        .header("X-Goog-AuthUser", "0").header("X-Origin", "https://music.youtube.com")
}

async fn full(http: &reqwest::Client, url: &str) -> Result<String> {
    let t = Instant::now();
    let r = http.get(url).header("User-Agent", UA).send().await?;
    let status = r.status();
    let len = r.bytes().await.map(|b| b.len()).unwrap_or(0);
    Ok(format!("{status} {len} bytes in {:?}", t.elapsed()))
}

#[tokio::main]
async fn main() -> Result<()> {
    let vid = std::env::args().nth(1).unwrap_or("4D7u5KF7SP8".into());
    let http = reqwest::Client::builder().gzip(true).build()?;
    eprintln!("start rss {:.1} MB", rss_mb());

    // --- page config
    let t = Instant::now();
    let page = auth(http.get("https://music.youtube.com/").header("User-Agent", UA)).send().await?.text().await?;
    let visitor = cap(r#""VISITOR_DATA":"([^"]+)""#, &page).context("visitor")?.to_string();
    let cver = cap(r#""INNERTUBE_CLIENT_VERSION":"([^"]+)""#, &page).context("cver")?.to_string();
    let js_url = cap(r#""jsUrl":"([^"]+)""#, &page).or(cap(r#""PLAYER_JS_URL":"([^"]+)""#, &page)).context("jsUrl")?.to_string();
    eprintln!("logged_in={:?} premium-ish flags: {:?}", cap(r#""LOGGED_IN":(true|false)"#, &page), regex::Regex::new(r#""(IS_SUBSCRIBER|HAS_UNLIMITED_ENTITLEMENT|is_premium)[^,]{0,20}"#).unwrap().find_iter(&page).map(|m| m.as_str()).take(5).collect::<Vec<_>>());
    eprintln!("page {:?}: client {cver} js {js_url}", t.elapsed());
    let t = Instant::now();
    let player_js = http.get(format!("https://music.youtube.com{js_url}")).header("User-Agent", UA).send().await?.text().await?;
    let sts: u64 = cap(r"(?:signatureTimestamp|sts)\s*:\s*(\d{5})", &player_js).context("sts")?.parse()?;
    eprintln!("player.js {} KB in {:?}, sts {sts}", player_js.len() / 1024, t.elapsed());

    // --- WEB_REMIX player
    let t = Instant::now();
    let body = json!({
        "videoId": vid,
        "context": {"client": {"clientName":"WEB_REMIX","clientVersion":cver,"hl":"en","gl":"US","visitorData":visitor}},
        "playbackContext": {"contentPlaybackContext": {"signatureTimestamp": sts, "html5Preference":"HTML5_PREF_WANTS"}},
        "racyCheckOk": true, "contentCheckOk": true
    });
    let resp: Value = auth(http.post("https://music.youtube.com/youtubei/v1/player?prettyPrint=false"))
        .header("User-Agent", UA).header("X-Goog-Visitor-Id", &visitor)
        .header("X-Youtube-Client-Name", "67").header("X-Youtube-Client-Version", &cver)
        .header("Origin", "https://music.youtube.com").json(&body).send().await?.json().await?;
    eprintln!("WEB_REMIX player {:?}: status {}", t.elapsed(), resp["playabilityStatus"]["status"]);
    let fmts = resp["streamingData"]["adaptiveFormats"].as_array().cloned().unwrap_or_default();
    let audio: Vec<_> = fmts.iter().filter(|f| f["mimeType"].as_str().unwrap_or("").starts_with("audio")).collect();
    eprintln!("   audio itags: {:?}", audio.iter().map(|f| f["itag"].as_i64().unwrap()).collect::<Vec<_>>());
    if let Some(f) = audio.iter().find(|f| f["itag"] == 774).or(audio.iter().find(|f| f["itag"] == 251)).or(audio.first()) {
        let (base, s, sp) = if let Some(u) = f["url"].as_str() {
            (u.to_string(), None, "sig".to_string())
        } else {
            let sc: std::collections::HashMap<_, _> = url::form_urlencoded::parse(f["signatureCipher"].as_str().unwrap().as_bytes()).into_owned().collect();
            (sc["url"].clone(), Some(sc["s"].clone()), sc.get("sp").cloned().unwrap_or("signature".into()))
        };
        let mut u = url::Url::parse(&base)?;
        let n = u.query_pairs().find(|(k, _)| k == "n").map(|(_, v)| v.into_owned()).context("n")?;
        for pass in ["cold", "preprocessed"] {
            let t = Instant::now();
            let input = if pass == "cold" { json!({"type":"player","player":player_js,"output_preprocessed":true}) } else {
                // second pass uses the cached preprocessed player
                json!({"type":"preprocessed","preprocessed_player": std::fs::read_to_string("/tmp/auris-proto-preprocessed.js")?})
            };
            let out = solve(input, &n, s.as_deref())?;
            if let Some(p) = out["preprocessed_player"].as_str() {
                std::fs::write("/tmp/auris-proto-preprocessed.js", p)?;
                eprintln!("   preprocessed player {} KB", p.len() / 1024);
            }
            eprintln!("   solve ({pass}) {:?}, rss now {:.1} MB, result type {}", t.elapsed(), rss_mb(), out["type"]);
            let rs = out["responses"].as_array().context("responses")?;
            let n2 = rs[0]["data"][&n].as_str().context("n out")?.to_string();
            let mut q: Vec<(String, String)> = u.query_pairs().into_owned().filter(|(k, _)| k != "n").collect();
            q.push(("n".into(), n2));
            if let Some(s) = &s {
                q.push((sp.clone(), rs[1]["data"][s].as_str().context("sig out")?.to_string()));
            }
            u.query_pairs_mut().clear().extend_pairs(q);
        }
        eprintln!("   WEB_REMIX itag {} ({} kbps) url check: {}", f["itag"], f["bitrate"].as_i64().unwrap_or(0)/1000, check(&http, u.as_str(), UA).await?);
        eprintln!("   contentLength {}; FULL download: {}", f["contentLength"], full(&http, u.as_str()).await?);
        for (name, id) in [("liked", "FEmusic_liked_videos"), ("home", "FEmusic_home"), ("history", "FEmusic_history")] {
            let b = json!({"browseId": id, "context": {"client": {"clientName":"WEB_REMIX","clientVersion":cver,"hl":"en","visitorData":visitor}}});
            let r: Value = auth(http.post("https://music.youtube.com/youtubei/v1/browse?prettyPrint=false")).header("User-Agent", UA).json(&b).send().await?.json().await?;
            let txt = r.to_string();
            eprintln!("   browse {name}: {} KB, error={}, musicResponsiveListItem count {}", txt.len()/1024, r["error"]["code"], txt.matches("musicResponsiveListItemRenderer").count() + txt.matches("musicTwoRowItemRenderer").count());
        }
    }

    // --- ANDROID_VR player
    let t = Instant::now();
    let body = json!({
        "videoId": vid,
        "context": {"client": {"clientName":"ANDROID_VR","clientVersion":"1.65.10","deviceMake":"Oculus","deviceModel":"Quest 3","androidSdkVersion":32,"userAgent":VR_UA,"osName":"Android","osVersion":"12L","hl":"en","gl":"US","visitorData":visitor}},
        "racyCheckOk": true, "contentCheckOk": true
    });
    let resp: Value = http.post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
        .header("User-Agent", VR_UA).header("X-Goog-Visitor-Id", &visitor)
        .header("X-Youtube-Client-Name", "28").header("X-Youtube-Client-Version", "1.65.10")
        .json(&body).send().await?.json().await?;
    eprintln!("ANDROID_VR player {:?}: status {}", t.elapsed(), resp["playabilityStatus"]["status"]);
    let fmts = resp["streamingData"]["adaptiveFormats"].as_array().cloned().unwrap_or_default();
    if let Some(f) = fmts.iter().find(|f| f["itag"] == 251) {
        let u = f["url"].as_str().context("vr url")?;
        eprintln!("   ANDROID_VR itag 251 check: {}", check(&http, u, VR_UA).await?);
    }
    eprintln!("end rss {:.1} MB", rss_mb());
    Ok(())
}
