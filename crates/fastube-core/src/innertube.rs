// InnerTube WEB_REMIX client: player / search / next, anonymous (cookie-less per the M3
// decision). Endpoints and body shapes per the December 2026 research in HANDOVER.md.

use crate::http;
use crate::models::{SearchResults, TrackMeta};
use crate::ytcfg;

const HOST: &str = "https://music.youtube.com/youtubei/v1";

fn context() -> serde_json::Value {
    let cfg = ytcfg::get();
    serde_json::json!({
        "client": {
            "clientName": "WEB_REMIX",
            "clientVersion": cfg.client_version,
            "hl": "en",
            "timeZone": "UTC",
            "utcOffsetMinutes": 0,
        },
        "request": {},
    })
}

fn endpoint(name: &str) -> String {
    let cfg = ytcfg::get();
    match &cfg.api_key {
        Some(key) => format!("{HOST}/{name}?key={key}&prettyPrint=false"),
        None => format!("{HOST}/{name}?prettyPrint=false"),
    }
}

pub fn player(video_id: &str) -> Result<serde_json::Value, String> {
    let body = serde_json::json!({
        "videoId": video_id,
        "context": context(),
        "contentCheckOk": true,
        "racyCheckOk": true,
    });
    let value = http::post_json(&endpoint("player"), &body)?;
    if let Some(status) = value.get("playabilityStatus").and_then(|s| s.get("status"))
        && status.as_str() != Some("OK")
    {
        return Err(format!(
            "playability: {} {}",
            status.as_str().unwrap_or("?"),
            value
                .pointer("/playabilityStatus/reason")
                .and_then(|r| r.as_str())
                .unwrap_or("")
        ));
    }
    Ok(value)
}

pub fn player_js_source() -> Result<String, String> {
    let cfg = ytcfg::get();
    if cfg.player_js.is_empty() {
        return Err("no player JS URL in ytcfg".into());
    }
    http::get_text(&cfg.player_js).ok_or_else(|| "player JS fetch failed".into())
}

/// search with a songs filter. params constants are the stable musicSearchType encodings
/// (research: lightly-unverified, refresh from a live capture if empty).
pub fn search_songs(query: &str) -> Result<SearchResults, String> {
    let body = serde_json::json!({
        "query": query,
        "params": "EgWKAQII",
        "context": context(),
    });
    let value = http::post_json(&endpoint("search"), &body)?;
    Ok(parse_search(&value))
}

pub fn next_queue(video_id: &str) -> Result<serde_json::Value, String> {
    let body = serde_json::json!({
        "videoId": video_id,
        "context": context(),
    });
    http::post_json(&endpoint("next"), &body)
}

/// Anonymous home feed: titled carousels of songs / playlists.
pub fn browse_home() -> Result<Vec<crate::models::HomeSection>, String> {
    let body = serde_json::json!({
        "browseId": "FEmusic_home",
        "context": context(),
    });
    let value = http::post_json(&endpoint("browse"), &body)?;
    Ok(parse_home(&value))
}

fn parse_home(value: &serde_json::Value) -> Vec<crate::models::HomeSection> {
    use crate::models::{HomeSection, TrackMeta};
    let mut sections = Vec::new();
    let list = value
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .or_else(|| value.pointer("/contents/sectionListRenderer/contents"))
        .and_then(|c| c.as_array())
        .cloned()
        .unwrap_or_default();
    for section in &list {
        let Some(shelf) = section.get("musicCarouselShelfRenderer") else {
            continue;
        };
        let title = shelf
            .pointer("/header/musicResponsiveHeaderRenderer/title")
            .and_then(runs_text)
            .unwrap_or_else(|| "More".into());
        let mut items = Vec::new();
        for content in shelf
            .get("contents")
            .and_then(|c| c.as_array())
            .into_iter()
            .flatten()
        {
            let Some(two_row) = content.get("musicTwoRowItemRenderer") else {
                continue;
            };
            let title = two_row
                .pointer("/title/runs/0/text")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string();
            let subtitle = two_row
                .pointer("/subtitle/runs")
                .and_then(|r| r.as_array())
                .map(|runs| {
                    runs.iter()
                        .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            let watch = two_row
                .pointer("/navigationEndpoint/watchEndpoint/videoId")
                .and_then(|v| v.as_str())
                .map(String::from);
            let playlist_id = two_row
                .pointer("/navigationEndpoint/browseEndpoint/browseId")
                .and_then(|v| v.as_str())
                .map(String::from);
            let cover = first_thumbnails(two_row);
            if title.is_empty() || (watch.is_none() && playlist_id.is_none()) {
                continue;
            }
            items.push(TrackMeta {
                id: watch.unwrap_or_default(),
                title,
                artist: subtitle,
                duration_secs: None,
                cover_url: cover,
                playlist_id,
            });
        }
        if !items.is_empty() {
            sections.push(HomeSection { title, items });
        }
    }
    sections
}

// ---------- response traversal (JSON shapes are noisy; helpers keep it contained) ----------

fn runs_text(node: &serde_json::Value) -> Option<String> {
    node.get("runs")
        .and_then(|r| r.as_array())
        .map(|runs| {
            runs.iter()
                .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
                .join("")
        })
        .filter(|s| !s.is_empty())
        .or_else(|| {
            node.get("simpleText")
                .and_then(|t| t.as_str())
                .map(String::from)
        })
}

fn first_thumbnails(node: &serde_json::Value) -> Option<String> {
    let candidates = [
        "/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails",
        "/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails",
        "/thumbnail/thumbnails",
    ];
    for path in candidates {
        if let Some(t) = node.pointer(path).and_then(|t| t.as_array())
            && let Some(last) = t.last()
            && let Some(u) = last.get("url").and_then(|u| u.as_str())
        {
            return Some(if u.starts_with("//") {
                format!("https:{u}")
            } else {
                u.to_string()
            });
        }
    }
    None
}

fn parse_duration_secs(node: &serde_json::Value) -> Option<f64> {
    // fixedColumns "3:45" style
    if let Some(text) = node
        .pointer("/fixedColumns/0/musicResponsiveListItemFlexColumnRenderer/text/runs/0/text")
        .and_then(|t| t.as_str())
    {
        return Some(parse_clock(text));
    }
    let raw = node.to_string();
    raw.contains("\"durationText\"")
        .then(|| extract_clock_anywhere(&raw))
        .flatten()
}

fn parse_clock(text: &str) -> f64 {
    let parts: Vec<f64> = text
        .split(':')
        .filter_map(|p| p.trim().parse().ok())
        .collect();
    match parts.as_slice() {
        [h, m, s] => h * 3600.0 + m * 60.0 + s,
        [m, s] => m * 60.0 + s,
        [s] => *s,
        _ => 0.0,
    }
}

fn extract_clock_anywhere(s: &str) -> Option<f64> {
    // find "12:34" or "1:02:03" patterns
    for token in s.split(['"', ',', '{', '}']) {
        if token.contains(':') {
            let t = token.trim();
            let ok = t.chars().all(|c| c.is_ascii_digit() || c == ':') && t.contains(':');
            if ok {
                return Some(parse_clock(t));
            }
        }
    }
    None
}

fn parse_search(value: &serde_json::Value) -> SearchResults {
    let mut results = SearchResults::default();
    let mut top_done = false;
    for section in value
        .pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(|c| c.as_array())
        .into_iter()
        .flatten()
    {
        for shelist in section
            .pointer("/musicShelfRenderer/contents")
            .and_then(|c| c.as_array())
            .into_iter()
            .flatten()
        {
            let Some(item) = shelist
                .get("musicResponsiveListItemRenderer")
                .or_else(|| shelist.get("musicCardShelfRenderer"))
            else {
                continue;
            };
            let is_card = item.get("musicCardShelfRenderer").is_some();
            let video_id = item
                .pointer("/playlistItemData/videoId")
                .or_else(|| item.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId"))
                .and_then(|v| v.as_str())
                .map(String::from);
            let Some(video_id) = video_id else { continue };

            let title = item
                .pointer("/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text")
                .and_then(runs_text)
                .or_else(|| {
                    item.pointer("/title").and_then(runs_text).or_else(|| {
                        item.get("title").and_then(|t| t.as_str()).map(String::from)
                    })
                })
                .unwrap_or_default();
            let artist = item
                .pointer("/flexColumns/1/musicResponsiveListItemFlexColumnRenderer/text")
                .and_then(runs_text)
                .unwrap_or_default();
            let duration = parse_duration_secs(item);
            let cover = first_thumbnails(item);

            let meta = TrackMeta {
                id: video_id,
                title,
                artist,
                duration_secs: duration,
                cover_url: cover,
                playlist_id: None,
            };
            if !top_done {
                results.top = Some(meta.clone());
                top_done = true;
            }
            if is_card {
                results.top = Some(meta);
                top_done = true;
                continue;
            }
            results.songs.push(meta);
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clock_shapes() {
        assert!((parse_clock("3:45") - 225.0).abs() < 1e-9);
        assert!((parse_clock("1:02:03") - 3723.0).abs() < 1e-9);
        assert!((parse_clock("8") - 8.0).abs() < 1e-9);
    }

    #[test]
    fn runs_text_joins() {
        let node = serde_json::json!({"runs": [{"text": "Medu"}, {"text": "sa"}]});
        assert_eq!(runs_text(&node).as_deref(), Some("Medusa"));
    }
}
