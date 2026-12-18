//! The signed-in Google session: the youtube.com cookies a browser would send.
//!
//! The cookies are full account credentials. They live only in [`Session`], whose
//! `Debug` is redacted, and are never logged, never sent to the UI, and only ever sent
//! to `*.youtube.com` (and google.com sign-in, which issued them).

use std::collections::BTreeMap;
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use sha1::{Digest, Sha1};

pub const ORIGIN: &str = "https://music.youtube.com";

/// Names that must be present for a session to authenticate API calls.
const REQUIRED: &[&str] = &["SAPISID"];

#[derive(Clone, PartialEq, Eq)]
pub struct Session {
    cookies: BTreeMap<String, String>,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("cookies", &format_args!("<{} redacted>", self.cookies.len()))
            .finish()
    }
}

impl Session {
    /// From a `Cookie:` header value (`a=1; b=2`). `None` if it can't sign API calls.
    pub fn from_cookie_header(header: &str) -> Option<Session> {
        let cookies: BTreeMap<String, String> = header
            .split(';')
            .filter_map(|kv| {
                let (k, v) = kv.trim().split_once('=')?;
                (!k.is_empty()).then(|| (k.to_string(), v.to_string()))
            })
            .collect();
        let s = Session { cookies };
        s.is_usable().then_some(s)
    }

    pub fn from_pairs<I: IntoIterator<Item = (String, String)>>(pairs: I) -> Option<Session> {
        let s = Session {
            cookies: pairs.into_iter().collect(),
        };
        s.is_usable().then_some(s)
    }

    pub fn is_usable(&self) -> bool {
        REQUIRED.iter().all(|n| self.cookies.get(*n).is_some_and(|v| !v.is_empty()))
    }

    /// Local namespace only. Never expose a cookie or its hash over IPC.
    pub(crate) fn download_scope(&self) -> String {
        let mut digest = Sha1::new();
        digest.update(b"auris-offline-v1");
        digest.update(self.cookies["SAPISID"].as_bytes());
        format!("{:x}", digest.finalize())
    }

    pub fn cookie_header(&self) -> String {
        self.cookies.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ")
    }

    pub fn cookie_names(&self) -> Vec<&str> {
        self.cookies.keys().map(String::as_str).collect()
    }

    /// `Authorization` header value: `SAPISIDHASH <ts>_<sha1("<ts> <SAPISID> <origin>")>`,
    /// as the web client computes it.
    pub fn authorization(&self) -> String {
        let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        self.authorization_at(ts)
    }

    fn authorization_at(&self, ts: u64) -> String {
        let sapisid = self.cookies.get("SAPISID").map(String::as_str).unwrap_or("");
        let digest = Sha1::digest(format!("{ts} {sapisid} {ORIGIN}").as_bytes());
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        format!("SAPISIDHASH {ts}_{hex}")
    }

    /// Apply `Set-Cookie` headers from a youtube.com response, as a browser would, so
    /// rotated cookies (`__Secure-*PSIDTS`) keep the session alive. Returns whether
    /// anything changed (the caller then persists the session).
    pub fn apply_set_cookies<'a>(&mut self, headers: impl IntoIterator<Item = &'a str>) -> bool {
        let mut changed = false;
        for h in headers {
            let mut parts = h.split(';');
            let Some((name, value)) = parts.next().and_then(|kv| kv.trim().split_once('=')) else {
                continue;
            };
            let mut domain_ok = false;
            let mut expired = false;
            for attr in parts {
                let (k, v) = attr.trim().split_once('=').unwrap_or((attr.trim(), ""));
                match k.to_ascii_lowercase().as_str() {
                    "domain" => {
                        let d = v.trim_start_matches('.').to_ascii_lowercase();
                        domain_ok = d == "youtube.com" || d == "music.youtube.com";
                    }
                    "max-age" => expired |= v.trim().starts_with('-') || v.trim() == "0",
                    "expires" => expired |= v.contains("1970"),
                    _ => {}
                }
            }
            // Host-only cookies of music.youtube.com (no Domain) also apply.
            if !domain_ok && !h.to_ascii_lowercase().contains("domain=") {
                domain_ok = true;
            }
            if !domain_ok {
                continue;
            }
            // Never let a response delete the credential itself; a server-side sign-out
            // shows up as rejected requests instead, which we handle.
            if expired {
                if !REQUIRED.contains(&name) && self.cookies.remove(name).is_some() {
                    changed = true;
                }
                continue;
            }
            if self.cookies.get(name).map(String::as_str) != Some(value) {
                self.cookies.insert(name.to_string(), value.to_string());
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_header_and_requires_sapisid() {
        assert!(Session::from_cookie_header("SID=a; HSID=b").is_none());
        let s = Session::from_cookie_header("SID=a; SAPISID=xyz; __Secure-3PSID=c=d").unwrap();
        assert_eq!(s.cookie_names(), vec!["SAPISID", "SID", "__Secure-3PSID"]);
        assert!(s.cookie_header().contains("__Secure-3PSID=c=d"));
    }

    #[test]
    fn sapisidhash_matches_reference() {
        // Reference: sha1("1700000000 abc https://music.youtube.com")
        let s = Session::from_cookie_header("SAPISID=abc").unwrap();
        let expected = {
            let d = Sha1::digest(b"1700000000 abc https://music.youtube.com");
            d.iter().map(|b| format!("{b:02x}")).collect::<String>()
        };
        assert_eq!(s.authorization_at(1_700_000_000), format!("SAPISIDHASH 1700000000_{expected}"));
    }

    #[test]
    fn debug_is_redacted() {
        let s = Session::from_cookie_header("SAPISID=supersecret").unwrap();
        let dbg = format!("{s:?}");
        assert!(!dbg.contains("supersecret"), "{dbg}");
    }

    #[test]
    fn set_cookie_rotation() {
        let mut s = Session::from_cookie_header("SAPISID=a; __Secure-1PSIDTS=old").unwrap();
        assert!(s.apply_set_cookies(["__Secure-1PSIDTS=new; Domain=.youtube.com; Path=/; Secure; HttpOnly"]));
        assert!(s.cookie_header().contains("__Secure-1PSIDTS=new"));
        // other domains ignored
        assert!(!s.apply_set_cookies(["NID=1; Domain=.google.com"]));
        // same value: no change
        assert!(!s.apply_set_cookies(["__Secure-1PSIDTS=new; Domain=.youtube.com"]));
        // deletions apply, except to the credential itself
        assert!(!s.apply_set_cookies(["SAPISID=; Domain=.youtube.com; Max-Age=0"]));
        assert!(s.is_usable());
        assert!(s.apply_set_cookies(["__Secure-1PSIDTS=; Domain=.youtube.com; Expires=Thu, 01 Jan 1970 00:00:00 GMT"]));
        assert!(!s.cookie_header().contains("PSIDTS"));
    }
}
