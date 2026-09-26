//! Signed-in requests (docs/specs/yt-client.md): the user's music.youtube.com
//! cookies plus `Authorization: SAPISIDHASH <ts>_<sha1(ts + " " + SAPISID + " " + origin)>`,
//! as ytmusicapi does.

use sha1::{Digest, Sha1};

use crate::{Error, Result};

pub const ORIGIN: &str = "https://music.youtube.com";

/// A browser session on music.youtube.com.
#[derive(Clone, PartialEq, Eq)]
pub struct Session {
    cookie: String,
    sapisid: String,
    /// Which signed-in Google account (`X-Goog-AuthUser`), usually 0.
    pub auth_user: u32,
}

impl std::fmt::Debug for Session {
    // Never print the cookies.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("auth_user", &self.auth_user)
            .finish_non_exhaustive()
    }
}

fn cookie_value<'a>(cookie: &'a str, name: &str) -> Option<&'a str> {
    cookie.split(';').find_map(|part| {
        let (k, v) = part.trim().split_once('=')?;
        (k.trim() == name).then(|| v.trim())
    })
}

impl Session {
    /// Accepts the `cookie` header copied from the browser: the bare value,
    /// `cookie: …`, or a whole block of request headers containing it.
    pub fn from_cookie_header(text: &str) -> Result<Self> {
        let text = text.trim();
        let line = text
            .lines()
            .find_map(|l| {
                let l = l.trim();
                let lower = l.to_ascii_lowercase();
                lower
                    .strip_prefix("cookie:")
                    .map(|_| l["cookie:".len()..].trim())
            })
            .unwrap_or(text);
        let cookie = line
            .trim_matches(|c| c == '"' || c == '\'')
            .trim()
            .to_owned();
        let sapisid = cookie_value(&cookie, "SAPISID")
            .or_else(|| cookie_value(&cookie, "__Secure-3PAPISID"))
            .filter(|v| !v.is_empty())
            .ok_or_else(|| Error::Auth("the cookies have no SAPISID: sign in first".into()))?
            .to_owned();
        Ok(Self {
            cookie,
            sapisid,
            auth_user: 0,
        })
    }

    /// Builds a session from cookie name/value pairs (the login window).
    pub fn from_pairs<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<Self> {
        let cookie = pairs
            .into_iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ");
        Self::from_cookie_header(&cookie)
    }

    pub fn cookie(&self) -> &str {
        &self.cookie
    }

    /// `SAPISIDHASH <ts>_<hex sha1>` for a request made at `now` (Unix seconds).
    pub fn authorization(&self, now: i64) -> String {
        let digest = Sha1::digest(format!("{now} {} {ORIGIN}", self.sapisid).as_bytes());
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        format!("SAPISIDHASH {now}_{hex}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_forms_people_paste() {
        let bare = "YSC=abc; SAPISID=abcDEF/xyz; HSID=1";
        let s = Session::from_cookie_header(bare).unwrap();
        assert_eq!(s.cookie(), bare);
        let with_name = format!("cookie: {bare}");
        assert_eq!(Session::from_cookie_header(&with_name).unwrap(), s);
        let block = format!("accept: */*\nCookie: {bare}\nuser-agent: x");
        assert_eq!(Session::from_cookie_header(&block).unwrap(), s);
        // Some browsers only expose the secure variant.
        let secure = Session::from_cookie_header("__Secure-3PAPISID=abcDEF/xyz; A=1").unwrap();
        assert_eq!(secure.authorization(1), s.authorization(1));
        assert!(Session::from_cookie_header("YSC=abc").is_err());
    }

    #[test]
    fn sapisidhash_matches_the_reference() {
        // sha1("1700000000 abcDEF/xyz https://music.youtube.com"), computed apart.
        let s = Session::from_cookie_header("SAPISID=abcDEF/xyz").unwrap();
        assert_eq!(
            s.authorization(1_700_000_000),
            "SAPISIDHASH 1700000000_d775e177d39ca2282089528fbfb753fc497b0851"
        );
    }

    #[test]
    fn debug_never_shows_cookies() {
        let s = Session::from_cookie_header("SAPISID=secret").unwrap();
        assert!(!format!("{s:?}").contains("secret"));
    }
}
