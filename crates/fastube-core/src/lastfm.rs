// Last.fm scrobbling (M10). Auth = browser token flow (user opens the auth URL, Last.fm
// redirects with a token, we exchange it for a session key). Session key lives in the
// Credential Manager vault. Signatures = md5(sorted params + secret) per their spec.
// Inert until the user fills api_key + api_secret (Settings > Connections).

use crate::http;
use md5::{Digest, Md5};
use zeroize::Zeroizing;

pub const CRED_TARGET: &str = "FasTUBE/LastfmSession";
pub const API_ROOT: &str = "https://ws.audioscrobbler.com/2.0/";

#[derive(Clone)]
pub struct Credentials {
    pub api_key: String,
    pub api_secret: String,
}

/// The auth URL the user opens; the token comes back in the redirect query.
pub fn auth_url(creds: &Credentials, token: &str) -> String {
    format!(
        "https://www.last.fm/api/auth/?api_key={}&token={token}",
        urlencode(&creds.api_key)
    )
}

pub fn md5_hex(data: &[u8]) -> String {
    let mut h = Md5::new();
    h.update(data);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// api_sig = md5 of params sorted by name (values NOT url-encoded) + the secret.
pub fn api_sig(params: &[(&str, &str)], secret: &str) -> String {
    let mut sorted: Vec<(&str, &str)> = params.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    let material: String = sorted
        .iter()
        .map(|(k, v)| format!("{k}{v}"))
        .collect::<Vec<_>>()
        .join("");
    md5_hex(format!("{material}{secret}").as_bytes())
}

/// token -> session key (stored by the caller in the vault).
pub fn get_session(creds: &Credentials, token: &str) -> Result<Zeroizing<String>, String> {
    let sig = api_sig(
        &[
            ("api_key", &creds.api_key),
            ("method", "auth.getSession"),
            ("token", token),
        ],
        &creds.api_secret,
    );
    let url = format!(
        "{API_ROOT}?method=auth.getSession&api_key={}&token={}&api_sig={sig}&format=json",
        urlencode(&creds.api_key),
        urlencode(token)
    );
    let resp = http::agent()
        .get(&url)
        .call()
        .map_err(|e| format!("lastfm session: {e}"))?;
    let value: serde_json::Value = resp.into_json().map_err(|e| format!("json: {e}"))?;
    value
        .pointer("/session/key")
        .and_then(|k| k.as_str())
        .map(|k| Zeroizing::new(k.to_string()))
        .ok_or_else(|| "no session key in response".into())
}

fn signed_post(
    creds: &Credentials,
    session: &str,
    params: Vec<(String, String)>,
) -> Result<(), String> {
    let sig_params: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .chain([("api_key", creds.api_key.as_str()), ("sk", session)])
        .collect();
    let sig = api_sig(&sig_params, &creds.api_secret);
    let mut body = String::from("format=json");
    for (k, v) in &params {
        body.push_str(&format!("&{}={}", urlencode(k), urlencode(v)));
    }
    body.push_str(&format!("&api_key={}", urlencode(&creds.api_key)));
    body.push_str(&format!("&sk={}", urlencode(session)));
    body.push_str(&format!("&api_sig={sig}"));
    let resp = http::agent()
        .post(API_ROOT)
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&body)
        .map_err(|e| format!("lastfm post: {e}"))?;
    let value: serde_json::Value = resp.into_json().map_err(|e| format!("json: {e}"))?;
    if value.get("error").is_some() {
        return Err(format!("lastfm error: {value}"));
    }
    Ok(())
}

/// Now-playing update (fire and forget).
pub fn update_now_playing(
    creds: &Credentials,
    session: &str,
    artist: &str,
    track: &str,
    album: &str,
    duration_secs: u64,
) -> Result<(), String> {
    signed_post(
        creds,
        session,
        vec![
            ("method".into(), "track.updateNowPlaying".into()),
            ("artist".into(), artist.into()),
            ("track".into(), track.into()),
            ("album".into(), album.into()),
            ("duration".into(), duration_secs.to_string()),
        ],
    )
}

/// One scrobble (timestamp = unix seconds the track STARTED).
pub fn scrobble(
    creds: &Credentials,
    session: &str,
    artist: &str,
    track: &str,
    album: &str,
    started_unix: u64,
    duration_secs: u64,
) -> Result<(), String> {
    signed_post(
        creds,
        session,
        vec![
            ("method".into(), "track.scrobble".into()),
            ("artist".into(), artist.into()),
            ("track".into(), track.into()),
            ("album".into(), album.into()),
            ("timestamp".into(), started_unix.to_string()),
            ("duration".into(), duration_secs.to_string()),
        ],
    )
}

fn urlencode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sig_is_sorted_and_secret_appended() {
        // Canonical Last.fm example shape: sorted params + secret, md5 lowercase hex.
        let sig = api_sig(&[("b", "2"), ("a", "1"), ("method", "x")], "secret");
        let expected = md5_hex(b"a1bx2methodxsecret");
        assert_eq!(sig, expected);
        assert_eq!(sig.len(), 32);
    }

    #[test]
    fn auth_url_contains_token_and_key() {
        let creds = Credentials {
            api_key: "KEY".into(),
            api_secret: "SECRET".into(),
        };
        let url = auth_url(&creds, "TOKEN123");
        assert!(url.contains("api_key=KEY"));
        assert!(url.contains("token=TOKEN123"));
    }

    #[test]
    fn urlencode_escapes_spaces() {
        assert_eq!(urlencode("a b&c"), "a%20b%26c");
    }
}
