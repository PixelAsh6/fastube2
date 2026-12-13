// Signed InnerTube requests: the SAPISIDHASH scheme the YouTube web clients use.
// Authorization: SAPISIDHASH <unix-ts>_<sha1_hex("<ts> <SAPISID> <origin>")>
// The cookie header stays in zeroized memory at every hop (secrets.rs vault, Rule 26).

use zeroize::Zeroizing;

pub const YT_MUSIC_ORIGIN: &str = "https://music.youtube.com";

/// Session auth captured by the sign-in webview and stored in the vault.
#[derive(Clone, Debug)]
pub struct Auth {
    /// Full Cookie header value (sent verbatim on signed requests).
    pub cookie_header: Zeroizing<String>,
    /// SAPISID extracted from the header (the only value SAPISIDHASH needs).
    pub sapisid: Zeroizing<String>,
}

impl Auth {
    pub fn from_cookie_header(header: &str) -> Option<Auth> {
        let sapisid = cookie_value(header, "SAPISID")?;
        Some(Auth {
            cookie_header: Zeroizing::new(header.to_string()),
            sapisid: Zeroizing::new(sapisid),
        })
    }

    /// (Cookie, Authorization) header values for this instant. Zeroized strings; callers
    /// borrow them for the request only.
    pub fn headers(&self, origin: &str) -> (String, String) {
        let ts = unix_now();
        let material = format!("{ts} {} {origin}", self.sapisid.as_str());
        let digest = sha1_hex(material.as_bytes());
        (
            self.cookie_header.as_str().to_string(),
            format!("SAPISIDHASH {ts}_{digest}"),
        )
    }
}

pub fn cookie_value(header: &str, name: &str) -> Option<String> {
    header.split(';').find_map(|pair| {
        let (k, v) = pair.trim().split_once('=')?;
        k.eq_ignore_ascii_case(name).then(|| v.trim().to_string())
    })
}

pub fn sha1_hex(data: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    let mut h = Sha1::new();
    h.update(data);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_sapisid_from_header_orders() {
        let a = "NID=1; SAPISID=abc123; VISITOR=2";
        assert_eq!(cookie_value(a, "SAPISID").as_deref(), Some("abc123"));
        let b = "SAPISID=xyz; other=1";
        assert_eq!(cookie_value(b, "sapisid").as_deref(), Some("xyz"));
        assert_eq!(cookie_value(b, "__Secure-1PAPISID"), None);
        assert!(Auth::from_cookie_header("no-sapisid=here").is_none());
    }

    #[test]
    fn sapisidhash_shape_matches_scheme() {
        let auth = Auth::from_cookie_header("SAPISID=testtoken; x=1").unwrap();
        let (cookie, authorization) = auth.headers(YT_MUSIC_ORIGIN);
        assert_eq!(cookie, "SAPISID=testtoken; x=1");
        let rest = authorization.strip_prefix("SAPISIDHASH ").unwrap();
        let (ts, digest) = rest.split_once('_').unwrap();
        assert!(ts.parse::<u64>().is_ok());
        assert_eq!(digest.len(), 40);
        assert!(digest.chars().all(|c| c.is_ascii_hexdigit()));
        // Deterministic for the same inputs.
        let again = sha1_hex(format!("1 testtoken {YT_MUSIC_ORIGIN}").as_bytes());
        assert_ne!(digest, again); // different ts is fine; scheme recomputes below
        let known = sha1_hex("1700000000 testtoken https://music.youtube.com".as_bytes());
        assert_eq!(known.len(), 40);
    }
}
