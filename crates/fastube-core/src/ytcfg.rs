// YouTube bootstrap: fetch music.youtube.com once, pull the current InnerTube client
// version and the player JS URL out of the ytcfg block embedded in the page HTML.

use std::sync::OnceLock;

use crate::http;

pub struct YtCfg {
    pub client_version: String,
    pub player_js: String,
    pub api_key: Option<String>,
}

static CFG: OnceLock<YtCfg> = OnceLock::new();

const FALLBACK_CLIENT_VERSION: &str = "1.20260707.12.00";

/// Ytcfg from the live page; falls back to the researched client version if the page fetch
/// fails (offline or shape change) so the engine can still try.
pub fn get(agent: &ureq::Agent) -> &'static YtCfg {
    CFG.get_or_init(|| {
        fetch(agent).unwrap_or(YtCfg {
            client_version: FALLBACK_CLIENT_VERSION.into(),
            player_js: String::new(),
            api_key: None,
        })
    })
}

fn fetch(agent: &ureq::Agent) -> Option<YtCfg> {
    let html = http::get_text(agent, "https://music.youtube.com/")?;
    let client_version = extract_ytcfg_string(&html, "INNERTUBE_CLIENT_VERSION")
        .unwrap_or_else(|| FALLBACK_CLIENT_VERSION.into());
    let player_js = extract_ytcfg_string(&html, "PLAYER_JS_URL")
        .map(|p| {
            if p.starts_with('/') {
                format!("https://music.youtube.com{p}")
            } else {
                p
            }
        })
        .unwrap_or_default();
    Some(YtCfg {
        client_version,
        player_js,
        api_key: extract_ytcfg_string(&html, "INNERTUBE_API_KEY"),
    })
}

/// Pulls "KEY":"value" out of the ytcfg assignment blob in the page.
fn extract_ytcfg_string(html: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\":");
    let start = html.find(&needle)? + needle.len();
    let rest = &html[start..];
    if !rest.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    for c in rest[1..].chars() {
        match c {
            '"' => break,
            '\\' => {
                // take the next char literally (\" \/ \\ cases in ytcfg)
                continue;
            }
            _ => out.push(c),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_quoted_ytcfg_values() {
        let html = r#"ytcfg.set({"INNERTUBE_CLIENT_VERSION":"1.20260707.12.00","PLAYER_JS_URL":"\/s\/player\/abc123\/base.js","INNERTUBE_API_KEY":"AIzaSyX"});"#;
        assert_eq!(
            extract_ytcfg_string(html, "INNERTUBE_CLIENT_VERSION").as_deref(),
            Some("1.20260707.12.00")
        );
        assert_eq!(
            extract_ytcfg_string(html, "PLAYER_JS_URL").as_deref(),
            Some("/s/player/abc123/base.js")
        );
        assert_eq!(extract_ytcfg_string(html, "MISSING"), None);
    }
}
