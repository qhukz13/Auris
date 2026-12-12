//! Solves the `n` and `sig` challenges on stream URLs with yt-dlp's EJS solver
//! (vendored in `ejs/`) in an embedded QuickJS.
//!
//! The solver always runs in a short-lived child process: the app's own executable,
//! re-run with [`CHILD_FLAG`]. Parsing YouTube's 2.7 MB player script grows the heap to
//! ~200 MB that malloc never returns. In a child it is gone once the child exits, and a
//! solver crash or hang cannot take the app with it. Every binary that uses
//! [`Solver`] must call [`maybe_run_child`] first thing in `main`.
//!
//! Protocol: the parent writes one JSON [`Request`] to the child's stdin and reads one
//! JSON [`Response`] from its stdout.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::error::{Error, Result};

pub const CHILD_FLAG: &str = "--auris-solve";

const LIB_JS: &str = include_str!("../ejs/lib.min.js");
const CORE_JS: &str = include_str!("../ejs/core.min.js");

#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    /// Path of the player script: raw (`preprocessed: false`) or EJS-preprocessed.
    pub player: PathBuf,
    pub preprocessed: bool,
    /// When solving a raw player, also write its preprocessed form here.
    pub save_preprocessed: Option<PathBuf>,
    pub n: Vec<String>,
    pub sig: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Response {
    pub n: HashMap<String, String>,
    pub sig: HashMap<String, String>,
    pub error: Option<String>,
}

/// Call first in `main()`: when this process was started as a solver child, does the
/// work and exits; otherwise returns immediately.
pub fn maybe_run_child() {
    if std::env::args().nth(1).as_deref() == Some(CHILD_FLAG) {
        let code = child_main();
        std::process::exit(code);
    }
}

fn child_main() -> i32 {
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        return 2;
    }
    let resp = match serde_json::from_str::<Request>(&input) {
        Ok(req) => solve_in_process(&req).unwrap_or_else(|e| Response {
            error: Some(e.to_string()),
            ..Default::default()
        }),
        Err(e) => Response {
            error: Some(format!("bad request: {e}")),
            ..Default::default()
        },
    };
    let out = serde_json::to_string(&resp).unwrap_or_else(|_| "{}".into());
    let _ = std::io::stdout().write_all(out.as_bytes());
    0
}

/// Runs the solver in this process. Only the child should call this.
pub fn solve_in_process(req: &Request) -> Result<Response> {
    let player = std::fs::read_to_string(&req.player)?;
    let mut requests = vec![];
    if !req.n.is_empty() {
        requests.push(json!({"type": "n", "challenges": req.n}));
    }
    if !req.sig.is_empty() {
        requests.push(json!({"type": "sig", "challenges": req.sig}));
    }
    let input = if req.preprocessed {
        json!({"type": "preprocessed", "preprocessed_player": player, "requests": requests})
    } else {
        json!({"type": "player", "player": player, "requests": requests, "output_preprocessed": req.save_preprocessed.is_some()})
    };
    let out = run_ejs(&input)?;
    if out["type"] == "error" {
        return Err(Error::Protocol(format!("solver: {}", out["error"])));
    }
    if let (Some(path), Some(pre)) = (&req.save_preprocessed, out["preprocessed_player"].as_str()) {
        crate::store::write_atomic(path, pre.as_bytes(), 0o600)?;
    }
    let mut resp = Response::default();
    let responses = out["responses"].as_array().cloned().unwrap_or_default();
    for (r, kind) in responses.iter().zip(requests.iter().map(|q| q["type"].as_str().unwrap_or(""))) {
        if r["type"] == "error" {
            return Err(Error::Protocol(format!("solver {kind}: {}", r["error"])));
        }
        let map: HashMap<String, String> = serde_json::from_value(r["data"].clone()).unwrap_or_default();
        match kind {
            "n" => resp.n = map,
            _ => resp.sig = map,
        }
    }
    Ok(resp)
}

fn run_ejs(input: &Value) -> Result<Value> {
    // Same harness yt-dlp uses for its QuickJS provider.
    let script = format!(
        "{LIB_JS}\n\
         function require(name){{const r=(lib?.lib??lib)[name];if(!r)throw `Missing library: ${{name}}`;return r;}}\n\
         if(typeof structuredClone!=='function'){{globalThis.structuredClone=x=>JSON.parse(JSON.stringify(x));}}\n\
         {CORE_JS}\n\
         JSON.stringify(jsc.default({input}));"
    );
    let rt = rquickjs::Runtime::new().map_err(|e| Error::Other(format!("quickjs: {e}")))?;
    rt.set_max_stack_size(8 << 20);
    let ctx = rquickjs::Context::full(&rt).map_err(|e| Error::Other(format!("quickjs: {e}")))?;
    let out: String = ctx.with(|c| {
        c.eval::<String, _>(script).map_err(|e| {
            let detail = c.catch();
            Error::Protocol(format!("solver script failed: {e} {detail:?}"))
        })
    })?;
    Ok(serde_json::from_str(&out)?)
}

/// Parent side: spawns the child for each batch of challenges.
#[derive(Clone, Debug)]
pub struct Solver {
    exe: PathBuf,
}

impl Solver {
    /// Uses this process's own executable (which must call [`maybe_run_child`]).
    pub fn current_exe() -> Result<Solver> {
        Ok(Solver {
            exe: std::env::current_exe()?,
        })
    }

    pub fn with_exe(exe: impl Into<PathBuf>) -> Solver {
        Solver { exe: exe.into() }
    }

    pub async fn solve(&self, req: &Request, timeout: Duration) -> Result<Response> {
        let mut child = tokio::process::Command::new(&self.exe)
            .arg(CHILD_FLAG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| Error::Other(format!("spawn solver: {e}")))?;
        let input = serde_json::to_vec(req)?;
        let mut stdin = child.stdin.take().ok_or_else(|| Error::Other("solver stdin".into()))?;
        let mut stdout = child.stdout.take().ok_or_else(|| Error::Other("solver stdout".into()))?;
        let work = async {
            stdin.write_all(&input).await?;
            drop(stdin);
            let mut out = Vec::new();
            stdout.read_to_end(&mut out).await?;
            let status = child.wait().await?;
            Ok::<_, std::io::Error>((out, status))
        };
        let (out, status) = match tokio::time::timeout(timeout, work).await {
            Ok(r) => r?,
            Err(_) => return Err(Error::Other("challenge solver timed out".into())),
        };
        if !status.success() {
            return Err(Error::Other(format!("challenge solver exited with {status}")));
        }
        let resp: Response = serde_json::from_slice(&out)?;
        if let Some(e) = resp.error {
            return Err(Error::Protocol(e));
        }
        Ok(resp)
    }
}

/// `signatureTimestamp` from a raw player script (`signatureTimestamp:20795` / `sts:20795`).
pub fn signature_timestamp(player_js: &str) -> Option<u64> {
    for pat in ["signatureTimestamp:", "signatureTimestamp=", "sts:"] {
        for (i, _) in player_js.match_indices(pat) {
            let digits: String = player_js[i + pat.len()..].chars().take_while(char::is_ascii_digit).collect();
            if digits.len() == 5 {
                return digits.parse().ok();
            }
        }
    }
    None
}

pub fn player_cache_paths(dir: &Path, player_id: &str) -> (PathBuf, PathBuf) {
    (dir.join(format!("{player_id}.raw.js")), dir.join(format!("{player_id}.pre.js")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_signature_timestamp() {
        assert_eq!(signature_timestamp("a,signatureTimestamp:20795,b"), Some(20795));
        assert_eq!(signature_timestamp("x={sts:20795}"), Some(20795));
        assert_eq!(signature_timestamp("sts:1,signatureTimestamp:12"), None);
    }
}
