// InnerTube WEB_REMIX client: player / search / next / browse, anonymous or signed in
// (cookies + SAPISIDHASH when a session is present). Endpoint shapes per the December
// 2026 research in HANDOVER.md.

use crate::auth::{Auth, YT_MUSIC_ORIGIN};
use crate::http;
use crate::models::{SearchResults, TrackMeta};
use crate::ytcfg;
use std::sync::RwLock;

const HOST: &str = "https://music.youtube.com/youtubei/v1";

/// Process-wide session (sign-in/sign-out swaps it). None = anonymous.
static SESSION: RwLock<Option<Auth>> = RwLock::new(None);

pub fn set_session(auth: Option<Auth>) {
    *SESSION.write().expect("session lock") = auth;
}

/// Clones the session for one request; None = anonymous.
fn session() -> Option<Auth> {
    SESSION.read().expect("session lock").clone()
}

/// POST an InnerTube endpoint, signing the request when a session exists.
fn post(name: &str, body: &serde_json::Value) -> Result<serde_json::Value, String> {
    let url = endpoint(name);
    match session() {
        Some(auth) => {
            // Per-request header copies are transient; the stored values stay zeroized.
            let (cookie, authorization) = auth.headers(YT_MUSIC_ORIGIN);
            http::post_json_auth(
                &url,
                body,
                &[
                    ("Cookie", cookie.as_str()),
                    ("Authorization", authorization.as_str()),
                    ("Origin", YT_MUSIC_ORIGIN),
                    ("X-Origin", YT_MUSIC_ORIGIN),
                ],
            )
        }
        None => http::post_json(&url, body),
    }
}

/// Creates a PRIVATE playlist (needs a signed session); returns the playlist id.
pub fn create_playlist(
    title: &str,
    description: &str,
    video_ids: &[String],
) -> Result<String, String> {
    let body = serde_json::json!({
        "title": title,
        "description": description,
        "privacyStatus": "PRIVATE",
        "videoIds": video_ids,
        "context": context(),
    });
    let value = post("playlist/create", &body)?;
    value
        .get("playlistId")
        .and_then(|p| p.as_str())
        .map(String::from)
        .ok_or_else(|| "no playlistId in create response".into())
}

/// Adds video ids to a playlist; dedupe-skip means duplicates land only once.
pub fn add_playlist_items(playlist_id: &str, video_ids: &[String]) -> Result<(), String> {
    let id = playlist_id.strip_prefix("VL").unwrap_or(playlist_id);
    let actions: Vec<serde_json::Value> = video_ids
        .iter()
        .map(|v| {
            serde_json::json!({
                "action": "ACTION_ADD_VIDEO",
                "addedVideoId": v,
                "dedupeOption": "DEDUPE_OPTION_SKIP",
            })
        })
        .collect();
    let body = serde_json::json!({
        "playlistId": id,
        "actions": actions,
        "context": context(),
    });
    let value = post("browse/edit_playlist", &body)?;
    match value.get("status").and_then(|s| s.as_str()) {
        Some(s) if s.contains("SUCCEEDED") => Ok(()),
        other => Err(format!("edit_playlist status: {other:?}")),
    }
}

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
    let value = post("player", &body)?;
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
    let value = post("search", &body)?;
    Ok(parse_search(&value))
}

pub fn next_queue(video_id: &str) -> Result<serde_json::Value, String> {
    let body = serde_json::json!({
        "videoId": video_id,
        "context": context(),
    });
    post("next", &body)
}

/// Anonymous home feed: titled carousels of songs / playlists.
pub fn browse_home() -> Result<Vec<crate::models::HomeSection>, String> {
    let body = serde_json::json!({
        "browseId": "FEmusic_home",
        "context": context(),
    });
    let value = post("browse", &body)?;
    Ok(parse_home(&value))
}

/// Explore tab: new releases, moods and charts (same carousel shapes as home).
pub fn browse_explore() -> Result<Vec<crate::models::HomeSection>, String> {
    let body = serde_json::json!({
        "browseId": "FEmusic_explore",
        "context": context(),
    });
    let value = post("browse", &body)?;
    Ok(parse_home(&value))
}

/// Signed-in library landing: the user's playlists / albums / artists as carousels
/// (same renderer shapes as the home feed, so the parser is shared).
pub fn browse_library() -> Result<Vec<crate::models::HomeSection>, String> {
    let body = serde_json::json!({
        "browseId": "FEmusic_library_landing",
        "context": context(),
    });
    let value = post("browse", &body)?;
    Ok(parse_home(&value))
}

/// A playlist/album page (MPREbpf... / VL... ids work anonymously).
pub fn browse_playlist(playlist_id: &str) -> Result<crate::models::PlaylistPage, String> {
    let body = serde_json::json!({
        "browseId": playlist_id,
        "context": context(),
    });
    let value = post("browse", &body)?;
    Ok(parse_playlist(playlist_id, &value))
}

fn parse_playlist(id: &str, value: &serde_json::Value) -> crate::models::PlaylistPage {
    use crate::models::{PlaylistPage, TrackMeta};
    let mut page = PlaylistPage {
        id: id.to_string(),
        ..PlaylistPage::default()
    };
    // Header sits in musicDetailHeaderRenderer (playlists) or
    // musicResponsiveHeaderRenderer (albums); location shifts, so find by key.
    if let Some(header) = find_renderer(value, "musicDetailHeaderRenderer")
        .or_else(|| find_renderer(value, "musicResponsiveHeaderRenderer"))
    {
        page.title = header.get("title").and_then(runs_text).unwrap_or_default();
        page.subtitle = header
            .get("subtitle")
            .and_then(runs_text)
            .unwrap_or_default();
        page.cover = first_thumbnails(header);
    }
    let Some(shelf) = find_renderer(value, "musicPlaylistShelfRenderer") else {
        return page;
    };
    for row in shelf
        .get("contents")
        .and_then(|c| c.as_array())
        .into_iter()
        .flatten()
    {
        let Some(item) = row.get("musicResponsiveListItemRenderer") else {
            continue;
        };
        let Some(video_id) = item
            .pointer("/playlistItemData/videoId")
            .or_else(|| {
                item.pointer(
                    "/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId",
                )
            })
            .and_then(|v| v.as_str())
            .map(String::from)
        else {
            continue;
        };
        let title = item
            .pointer("/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text")
            .and_then(runs_text)
            .unwrap_or_default();
        // Column 1 is "artist • album • year"; artist leads.
        let artist = item
            .pointer("/flexColumns/1/musicResponsiveListItemFlexColumnRenderer/text")
            .and_then(runs_text)
            .map(|t| t.split(" • ").next().unwrap_or(&t).trim().to_string())
            .unwrap_or_default();
        let duration = parse_duration_secs(item);
        let cover = first_thumbnails(item);
        page.tracks.push(TrackMeta {
            id: video_id,
            title,
            artist,
            duration_secs: duration,
            cover_url: cover,
            playlist_id: None,
        });
    }
    page
}

/// Depth-first search for the first object under `key` anywhere in the response
/// (header/shelf locations vary across browse targets).
fn find_renderer<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if let Some(obj) = value.as_object() {
        if let Some(found) = obj.get(key) {
            return Some(found);
        }
        for child in obj.values() {
            if let Some(found) = find_renderer(child, key) {
                return Some(found);
            }
        }
    } else if let Some(arr) = value.as_array() {
        for child in arr {
            if let Some(found) = find_renderer(child, key) {
                return Some(found);
            }
        }
    }
    None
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

    #[test]
    fn parses_playlist_page_fixture() {
        let value = serde_json::json!({
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "musicDetailHeaderRenderer": {
                                            "title": {"runs": [{"text": "Ash Mix"}]},
                                            "subtitle": {"runs": [
                                                {"text": "PixelAsh"}, {"text": " - 2 songs"}
                                            ]},
                                            "thumbnail": {
                                                "musicThumbnailRenderer": {
                                                    "thumbnail": {
                                                        "thumbnails": [{"url": "//lh3.example.com/a.jpg"}]
                                                    }
                                                }
                                            }
                                        }
                                    }, {
                                        "musicPlaylistShelfRenderer": {
                                            "contents": [{
                                                "musicResponsiveListItemRenderer": {
                                                    "playlistItemData": {"videoId": "abc123"},
                                                    "flexColumns": [
                                                        {"musicResponsiveListItemFlexColumnRenderer":
                                                            {"text": {"runs": [{"text": "Song One"}]}}},
                                                        {"musicResponsiveListItemFlexColumnRenderer":
                                                            {"text": {"runs": [{"text": "Artist X • Album Y • 2024"}]}}}
                                                    ],
                                                    "fixedColumns": [
                                                        {"musicResponsiveListItemFlexColumnRenderer":
                                                            {"text": {"runs": [{"text": "3:45"}]}}}
                                                    ]
                                                }
                                            }, {
                                                "musicResponsiveListItemRenderer": {
                                                    "flexColumns": []
                                                }
                                            }]
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        });
        let page = parse_playlist("VLtest123", &value);
        assert_eq!(page.id, "VLtest123");
        assert_eq!(page.title, "Ash Mix");
        assert_eq!(page.subtitle, "PixelAsh - 2 songs");
        assert_eq!(page.cover.as_deref(), Some("https://lh3.example.com/a.jpg"));
        assert_eq!(page.tracks.len(), 1);
        let tr = &page.tracks[0];
        assert_eq!(tr.id, "abc123");
        assert_eq!(tr.title, "Song One");
        assert_eq!(tr.artist, "Artist X");
        assert!((tr.duration_secs.unwrap() - 225.0).abs() < 1e-9);
    }

    #[test]
    fn find_renderer_searches_nested() {
        let v = serde_json::json!({"a": [{"b": {"musicPlaylistShelfRenderer": {"x": 1}}}]});
        assert!(find_renderer(&v, "musicPlaylistShelfRenderer").is_some());
        assert!(find_renderer(&v, "musicNothingRenderer").is_none());
    }
}
