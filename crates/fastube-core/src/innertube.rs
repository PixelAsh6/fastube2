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

/// visionOS player client constants: direct HLS + adaptive streams with no PO token.
/// The web REMIX client answers UNPLAYABLE ("The page needs to be reloaded") for regular
/// videos, which forced every resolve onto the slow yt-dlp fallback. Client shape from
/// public client-lineage research (behavior reference only).
const VISIONOS_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
const VISIONOS_NAME: &str = "VISIONOS";
const VISIONOS_VERSION: &str = "1.02";
const VISIONOS_ID: &str = "101";

pub fn player(video_id: &str) -> Result<serde_json::Value, String> {
    // visionOS client first (works anonymously, no PO token); fall back to the REMIX
    // client so signed-in account-restricted content still resolves.
    match player_with_client(video_id, true) {
        Ok(v) => Ok(v),
        Err(vision_err) => player_with_client(video_id, false)
            .map_err(|remix_err| format!("visionOS: {vision_err}; remix: {remix_err}")),
    }
}

fn player_with_client(video_id: &str, vision: bool) -> Result<serde_json::Value, String> {
    let client = if vision {
        // The visionOS player refuses anonymous calls without a visitor id (bot check).
        let vd = ytcfg::get().visitor_data.clone();
        serde_json::json!({
            "clientName": VISIONOS_NAME,
            "clientVersion": VISIONOS_VERSION,
            "deviceMake": "Apple",
            "deviceModel": "RealityDevice17,1",
            "userAgent": VISIONOS_UA,
            "osName": "visionOS",
            "osVersion": "26.5.23O471",
            "hl": "en",
            "gl": "US",
            "visitorData": vd,
        })
    } else {
        context().get("client").cloned().unwrap_or_default()
    };
    let body = serde_json::json!({
        "videoId": video_id,
        "context": { "client": client },
        "contentCheckOk": true,
        "racyCheckOk": true,
    });
    let value = if vision {
        let url = "https://www.youtube.com/youtubei/v1/player?prettyPrint=false";
        let vd = ytcfg::get().visitor_data.clone();
        let mut headers = vec![
            ("User-Agent", VISIONOS_UA),
            ("X-YouTube-Client-Name", VISIONOS_ID),
            ("X-YouTube-Client-Version", VISIONOS_VERSION),
        ];
        if !vd.is_empty() {
            headers.push(("X-Goog-Visitor-Id", vd.as_str()));
        }
        http::post_json_auth(url, &body, &headers)?
    } else {
        post("player", &body)?
    };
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

/// Home feed: chips + shelf sections (optionally filtered by a chip's params).
pub fn browse_home(params: Option<&str>) -> Result<crate::models::HomeFeed, String> {
    let mut body = serde_json::json!({
        "browseId": "FEmusic_home",
        "context": context(),
    });
    if let Some(p) = params {
        body["params"] = serde_json::Value::String(p.to_string());
    }
    let value = post("browse", &body)?;
    Ok(parse_home_feed(&value))
}

/// Explore tab fallback: the single FEmusic_explore browse (moods buttons, new releases,
/// trending). The richer three-call explore lives in browse_charts / browse_new_releases /
/// browse_moods.
pub fn browse_explore() -> Result<Vec<crate::models::HomeSection>, String> {
    let body = serde_json::json!({
        "browseId": "FEmusic_explore",
        "context": context(),
    });
    let value = post("browse", &body)?;
    Ok(parse_home_sections(&value))
}

/// Signed-in library landing: the user's playlists / albums / artists as carousels
/// (same renderer shapes as the home feed, so the parser is shared).
pub fn browse_library() -> Result<Vec<crate::models::HomeSection>, String> {
    let body = serde_json::json!({
        "browseId": "FEmusic_library_landing",
        "context": context(),
    });
    let value = post("browse", &body)?;
    Ok(parse_home_sections(&value))
}

/// The sidebar playlist list: saved playlists from the liked-playlists continuation
/// (same request shape ytm-rs uses; the token embeds FEmusic_liked_playlists).
pub fn browse_saved_playlists() -> Result<Vec<crate::models::TrackMeta>, String> {
    const SAVED_TOKEN: &str =
        "4qmFsgIrEhdGRW11c2ljX2xpa2VkX3BsYXlsaXN0cxoQZ2dNR0tnUUlBQkFCb0FZQg%3D%3D";
    let body = serde_json::json!({ "continuation": SAVED_TOKEN, "context": context() });
    let value = post("browse", &body)?;
    let mut out = parse_saved_playlists_page(&value);
    // Later pages arrive as reload continuations with grid continuation items.
    let mut token = next_grid_token(&value);
    let mut pages = 0;
    while let Some(t) = token {
        if pages >= 12 || out.len() >= 500 {
            break;
        }
        let body = serde_json::json!({ "continuation": t, "context": context() });
        let value = post("browse", &body)?;
        for action in value
            .pointer("/onResponseReceivedActions")
            .and_then(|c| c.as_array())
            .into_iter()
            .flatten()
        {
            for item in action
                .pointer("/appendContinuationItemsAction/continuationItems")
                .and_then(|c| c.as_array())
                .into_iter()
                .flatten()
            {
                if let Some(t) = item
                    .get("musicTwoRowItemRenderer")
                    .and_then(card_from_two_row)
                {
                    out.push(t);
                }
            }
        }
        token = next_grid_token(&value);
        pages += 1;
    }
    Ok(out)
}

/// First page of saved playlists (sectionListContinuation with grid shelves).
fn parse_saved_playlists_page(value: &serde_json::Value) -> Vec<crate::models::TrackMeta> {
    let mut out = Vec::new();
    for section in value
        .pointer("/continuationContents/sectionListContinuation/contents")
        .and_then(|c| c.as_array())
        .into_iter()
        .flatten()
    {
        for item in section
            .pointer("/gridRenderer/items")
            .and_then(|c| c.as_array())
            .into_iter()
            .flatten()
        {
            if let Some(t) = item
                .get("musicTwoRowItemRenderer")
                .and_then(card_from_two_row)
            {
                out.push(t);
            }
        }
    }
    out
}

/// Explore: Charts (top songs / artists) as home-style sections.
pub fn browse_charts() -> Result<Vec<crate::models::HomeSection>, String> {
    let body = serde_json::json!({
        "browseId": "FEmusic_charts",
        "params": "sgYPRkVtdXNpY19leHBsb3Jl",
        "context": context(),
    });
    let value = post("browse", &body)?;
    Ok(parse_home_sections(&value))
}

/// Explore: the New releases album grid as one cards section.
pub fn browse_new_releases() -> Result<crate::models::HomeSection, String> {
    let body = serde_json::json!({
        "browseId": "FEmusic_new_releases_albums",
        "context": context(),
    });
    let value = post("browse", &body)?;
    let mut items = Vec::new();
    for section in value
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(|c| c.as_array())
        .into_iter()
        .flatten()
    {
        for item in section
            .pointer("/gridRenderer/items")
            .and_then(|c| c.as_array())
            .into_iter()
            .flatten()
        {
            if let Some(t) = item.get("musicTwoRowItemRenderer").and_then(card_from_two_row) {
                items.push(t);
            }
        }
    }
    Ok(crate::models::HomeSection {
        title: "New releases".into(),
        strapline: None,
        kind: crate::models::ShelfKind::Cards,
        items,
    })
}

/// A mood/genre category page (opened from the moods grid params).
pub fn browse_mood_category(params: &str) -> Result<Vec<crate::models::HomeSection>, String> {
    let body = serde_json::json!({
        "browseId": "FEmusic_moods_and_genres_category",
        "params": params,
        "context": context(),
    });
    let value = post("browse", &body)?;
    Ok(parse_home_sections(&value))
}

/// Explore: Moods & genres button grid (label + browse params per button).
pub fn browse_moods() -> Result<Vec<crate::models::MoodLink>, String> {
    let body = serde_json::json!({
        "browseId": "FEmusic_moods_and_genres",
        "context": context(),
    });
    let value = post("browse", &body)?;
    let mut out = Vec::new();
    for section in value
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(|c| c.as_array())
        .into_iter()
        .flatten()
    {
        for item in section
            .pointer("/gridRenderer/items")
            .and_then(|c| c.as_array())
            .into_iter()
            .flatten()
        {
            if let Some(btn) = item.get("musicNavigationButtonRenderer") {
                let label = btn
                    .pointer("/buttonText/runs/0/text")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let params = btn
                    .pointer("/clickCommand/browseEndpoint/params")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                if !label.is_empty() && !params.is_empty() {
                    out.push(crate::models::MoodLink {
                        label: label.to_string(),
                        params: params.to_string(),
                    });
                }
            }
        }
    }
    Ok(out)
}

/// The signed-in account's display name + avatar (last thumbnail is the largest).
pub fn account_info() -> Result<(String, Option<String>), String> {
    let value = post(
        "account/account_menu",
        &serde_json::json!({ "context": context() }),
    )?;
    parse_account_info(&value)
}

/// Reads the active account header out of an account_menu response (offline-testable).
fn parse_account_info(value: &serde_json::Value) -> Result<(String, Option<String>), String> {
    let header = find_renderer(value, "activeAccountHeaderRenderer")
        .ok_or("no activeAccountHeaderRenderer in account menu")?;
    let name = header
        .get("accountName")
        .and_then(runs_text)
        .unwrap_or_default();
    let photo = header
        .pointer("/accountPhoto/thumbnails")
        .and_then(|t| t.as_array())
        .and_then(|thumbs| thumbs.last())
        .and_then(|t| t.get("url"))
        .and_then(|u| u.as_str())
        .map(String::from);
    Ok((name, photo))
}

/// Song radio queue: the playlist panel of a `next` call seeded by a song, or by a
/// collection's mix id (RDAMPL...) when one is known.
pub fn radio_queue(
    video_id: &str,
    mix_playlist_id: Option<&str>,
) -> Result<(Vec<crate::models::TrackMeta>, Option<String>), String> {
    let playlist_id = mix_playlist_id
        .map(String::from)
        .unwrap_or_else(|| format!("RDAMVM{video_id}"));
    let body = serde_json::json!({
        "playlistId": playlist_id,
        "params": "wAEB8gECeAE%3D",
        "enablePersistentPlaylistPanel": true,
        "isAudioOnly": true,
        "tunerSettingValue": "AUTOMIX_SETTING_NORMAL",
        "context": context(),
    });
    let value = post("next", &body)?;
    Ok(parse_radio(&value))
}

/// Autoplay top-up: the next batch of a radio via its continuation token.
pub fn radio_continuation(
    token: &str,
) -> Result<(Vec<crate::models::TrackMeta>, Option<String>), String> {
    let body = serde_json::json!({
        "continuation": token,
        "enablePersistentPlaylistPanel": true,
        "isAudioOnly": true,
        "context": context(),
    });
    let value = post("next", &body)?;
    Ok(parse_radio(&value))
}

/// Reads a radio playlist panel (first page or continuation page).
fn parse_radio(value: &serde_json::Value) -> (Vec<crate::models::TrackMeta>, Option<String>) {
    let panel = value
        .pointer("/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs/0/tabRenderer/content/musicQueueRenderer/content/playlistPanelRenderer")
        .or_else(|| value.pointer("/continuationContents/playlistPanelContinuation"));
    let mut out = Vec::new();
    if let Some(contents) = panel
        .and_then(|p| p.get("contents"))
        .and_then(|c| c.as_array())
    {
        for item in contents {
            let renderer = item.get("playlistPanelVideoRenderer").or_else(|| {
                item.pointer(
                    "/playlistPanelVideoWrapperRenderer/primaryRenderer/playlistPanelVideoRenderer",
                )
            });
            let Some(r) = renderer else { continue };
            let id = r
                .get("videoId")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            if id.is_empty() {
                continue;
            }
            let title = r.get("title").and_then(runs_text).unwrap_or_default();
            let byline = r
                .get("longBylineText")
                .and_then(runs_text)
                .unwrap_or_default();
            let artist = byline
                .split(" • ")
                .next()
                .unwrap_or(&byline)
                .trim()
                .to_string();
            let duration = r
                .get("lengthText")
                .and_then(runs_text)
                .map(|t| parse_clock(&t));
            let cover = first_thumbnails(r);
            out.push(crate::models::TrackMeta {
                id: id.to_string(),
                title,
                artist,
                duration_secs: duration,
                cover_url: cover,
                playlist_id: None,
                ..Default::default()
            });
        }
    }
    let token = panel
        .and_then(|p| p.pointer("/continuations/0/nextRadioContinuationData/continuation"))
        .and_then(|v| v.as_str())
        .map(String::from);
    (out, token)
}

/// Top-bar search suggestions: text entries plus optional song rows.
pub fn suggestions(input: &str) -> Result<crate::models::SearchSuggestions, String> {
    let body = serde_json::json!({ "input": input, "context": context() });
    let value = post("music/get_search_suggestions", &body)?;
    let mut out = crate::models::SearchSuggestions::default();
    let sections = value
        .pointer("/contents")
        .and_then(|c| c.as_array())
        .cloned()
        .unwrap_or_default();
    for (i, section) in sections.iter().enumerate() {
        let Some(entries) = section
            .pointer("/searchSuggestionsSectionRenderer/contents")
            .and_then(|c| c.as_array())
        else {
            continue;
        };
        if i == 0 {
            for entry in entries {
                let text = entry
                    .pointer("/searchSuggestionRenderer/suggestion")
                    .or_else(|| entry.pointer("/historySuggestionRenderer/suggestion"))
                    .and_then(runs_text);
                if let Some(t) = text {
                    out.text.push(t);
                }
            }
        } else {
            for entry in entries {
                if let Some(hit) = entry
                    .get("musicResponsiveListItemRenderer")
                    .and_then(row_from_list_item)
                {
                    out.hits.push(hit);
                }
            }
        }
    }
    Ok(out)
}

/// Trailing continuation token of a grid/shelf page (continuationItemRenderer).
fn next_grid_token(value: &serde_json::Value) -> Option<String> {
    fn walk(value: &serde_json::Value) -> Option<String> {
        if let Some(obj) = value.as_object() {
            if let Some(t) = obj
                .get("continuationItemRenderer")
                .and_then(|cir| cir.pointer("/continuationEndpoint/continuationCommand/token"))
                .and_then(|v| v.as_str())
            {
                return Some(t.to_string());
            }
            for child in obj.values() {
                if let Some(found) = walk(child) {
                    return Some(found);
                }
            }
        } else if let Some(arr) = value.as_array() {
            for child in arr {
                if let Some(found) = walk(child) {
                    return Some(found);
                }
            }
        }
        None
    }
    walk(value)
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

/// Header fields only (no rows, no network): shared by the full parse and offline tests.
fn parse_playlist_header(id: &str, value: &serde_json::Value) -> crate::models::PlaylistPage {
    let mut page = crate::models::PlaylistPage {
        id: id.to_string(),
        ..Default::default()
    };
    // Own playlists wrap the header in the editable renderer; albums and editorial
    // playlists use musicResponsiveHeaderRenderer; older shapes use musicDetailHeaderRenderer.
    let editable = find_renderer(value, "musicEditablePlaylistDetailHeaderRenderer");
    page.own = editable.is_some();
    let header = editable
        .and_then(|e| e.get("header"))
        .or_else(|| find_renderer(value, "musicResponsiveHeaderRenderer"))
        .or_else(|| find_renderer(value, "musicDetailHeaderRenderer"));
    if let Some(header) = header {
        page.title = header
            .get("title")
            .and_then(header_title)
            .unwrap_or_default();
        let subtitle = header
            .get("subtitle")
            .and_then(runs_text)
            .unwrap_or_default();
        page.kind_label = subtitle
            .split_whitespace()
            .next()
            .unwrap_or("Playlist")
            .to_string();
        page.year = subtitle
            .split_whitespace()
            .rev()
            .find(|w| w.len() == 4 && w.chars().all(|c| c.is_ascii_digit()))
            .map(String::from);
        page.subtitle = subtitle.clone();
        // Owner: facepile avatar stack text, else the text before the first bullet.
        page.owner = header
            .pointer("/facepile/avatarStackViewModel/text/content")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        if page.owner.is_empty() {
            let head = subtitle.split(" • ").next().unwrap_or("").trim();
            if head != page.kind_label {
                page.owner = head.to_string();
            }
        }
        page.track_count = header
            .get("secondSubtitle")
            .and_then(runs_text)
            .as_deref()
            .and_then(leading_int);
        page.description = header
            .pointer("/description/musicDescriptionShelfRenderer/description")
            .and_then(runs_text);
        page.cover = first_thumbnails(header);
    }
    page
}

fn parse_playlist(id: &str, value: &serde_json::Value) -> crate::models::PlaylistPage {
    let mut page = parse_playlist_header(id, value);
    let Some(shelf) = find_renderer(value, "musicPlaylistShelfRenderer")
        .or_else(|| find_renderer(value, "musicShelfRenderer"))
    else {
        return page;
    };
    append_shelf_rows(shelf, &mut page.tracks);
    // Follow continuation pages; albums are single-page, mixes never end (cap them).
    let cap: usize = if id.contains("MPREb") {
        1
    } else if id.contains("RD") {
        500
    } else {
        3000
    };
    let mut token = shelf
        .pointer("/continuations/0/nextContinuationData/continuation")
        .and_then(|v| v.as_str())
        .map(String::from)
        .or_else(|| next_grid_token(shelf));
    while let Some(t) = token {
        if page.tracks.len() >= cap {
            break;
        }
        let body = serde_json::json!({ "continuation": t, "context": context() });
        let Ok(next_value) = post("browse", &body) else {
            break;
        };
        let rows = next_value
            .pointer("/continuationContents/musicPlaylistShelfContinuation/contents")
            .cloned()
            .or_else(|| {
                next_value
                    .pointer("/onResponseReceivedActions")
                    .and_then(|a| a.as_array())
                    .and_then(|a| a.first())
                    .map(|a| {
                        a.pointer("/appendContinuationItemsAction/continuationItems")
                            .cloned()
                            .unwrap_or_default()
                    })
            });
        let Some(rows) = rows else {
            break;
        };
        for row in rows.as_array().into_iter().flatten() {
            if let Some(track) = row
                .get("musicResponsiveListItemRenderer")
                .and_then(row_from_list_item)
            {
                page.tracks.push(track);
            }
        }
        token = next_value
            .pointer("/continuationContents/musicPlaylistShelfContinuation/continuations/0/nextContinuationData/continuation")
            .and_then(|v| v.as_str())
            .map(String::from)
            .or_else(|| next_grid_token(&next_value));
    }
    page.tracks.truncate(cap);
    page.total_duration_secs = page.tracks.iter().filter_map(|t| t.duration_secs).sum();
    page
}

/// Header + first shelf only, no network: tests run this on captured fixtures.
#[cfg(test)]
fn parse_playlist_offline(id: &str, value: &serde_json::Value) -> crate::models::PlaylistPage {
    let mut page = parse_playlist_header(id, value);
    if let Some(shelf) = find_renderer(value, "musicPlaylistShelfRenderer")
        .or_else(|| find_renderer(value, "musicShelfRenderer"))
    {
        append_shelf_rows(shelf, &mut page.tracks);
        page.total_duration_secs = page.tracks.iter().filter_map(|t| t.duration_secs).sum();
    }
    page
}

fn append_shelf_rows(shelf: &serde_json::Value, out: &mut Vec<crate::models::TrackMeta>) {
    for row in shelf
        .get("contents")
        .and_then(|c| c.as_array())
        .into_iter()
        .flatten()
    {
        if let Some(track) = row
            .get("musicResponsiveListItemRenderer")
            .and_then(row_from_list_item)
        {
            out.push(track);
        }
    }
}

/// "338 songs" / "1,742 songs" -> 338 / 1742.
fn leading_int(text: &str) -> Option<usize> {
    let digits: String = text
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',' || *c == '.')
        .filter(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// Title nodes arrive as runs, a single run object, or plain text depending on renderer.
fn header_title(node: &serde_json::Value) -> Option<String> {
    if let Some(t) = runs_text(node) {
        return Some(t);
    }
    node.get("run")
        .and_then(|r| r.get("text"))
        .and_then(|t| t.as_str())
        .map(String::from)
        .filter(|t| !t.is_empty())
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

fn parse_home_feed(value: &serde_json::Value) -> crate::models::HomeFeed {
    let chips = parse_chips(value);
    let sections = parse_home_sections(value);
    let continuation = value
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/continuations/0/nextContinuationData/continuation")
        .and_then(|v| v.as_str())
        .map(String::from);
    crate::models::HomeFeed {
        chips,
        sections,
        continuation,
    }
}

/// Home filter chips (chip cloud): label + browse params + selected flag.
fn parse_chips(value: &serde_json::Value) -> Vec<crate::models::MoodChip> {
    let mut out = Vec::new();
    let Some(chips) = value
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/header/chipCloudRenderer/chips")
        .and_then(|c| c.as_array())
    else {
        return out;
    };
    for chip in chips {
        let Some(c) = chip.get("chipCloudChipRenderer") else {
            continue;
        };
        let label = c.get("text").and_then(runs_text).unwrap_or_default();
        if label.is_empty() {
            continue;
        }
        let selected = c
            .get("isSelected")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let params_node = if selected {
            c.pointer("/onDeselectedCommand/browseEndpoint/params")
        } else {
            c.pointer("/navigationEndpoint/browseEndpoint/params")
        };
        let params = params_node
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        out.push(crate::models::MoodChip {
            label,
            params,
            selected,
        });
    }
    out
}

/// Every shelf-shaped page parses into sections: home, explore, charts, library.
fn parse_home_sections(value: &serde_json::Value) -> Vec<crate::models::HomeSection> {
    let mut sections = Vec::new();
    let list = value
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .or_else(|| value.pointer("/contents/sectionListRenderer/contents"))
        .or_else(|| value.pointer("/continuationContents/sectionListContinuation/contents"))
        .and_then(|c| c.as_array())
        .cloned()
        .unwrap_or_default();
    for section in &list {
        // Explore "New releases" style grids of album cards.
        if let Some(grid) = section.get("gridRenderer") {
            let mut items = Vec::new();
            for item in grid
                .get("items")
                .and_then(|c| c.as_array())
                .into_iter()
                .flatten()
            {
                if let Some(t) = item
                    .get("musicTwoRowItemRenderer")
                    .and_then(card_from_two_row)
                {
                    items.push(t);
                }
            }
            let title = grid
                .pointer("/header/gridHeaderRenderer/title")
                .and_then(runs_text)
                .unwrap_or_default();
            if !items.is_empty() {
                sections.push(crate::models::HomeSection {
                    title,
                    strapline: None,
                    kind: crate::models::ShelfKind::Cards,
                    items,
                });
            }
            continue;
        }
        let Some(shelf) = section.get("musicCarouselShelfRenderer") else {
            continue;
        };
        let header = shelf.get("header");
        let title = header
            .and_then(|h| h.get("musicCarouselShelfBasicHeaderRenderer"))
            .and_then(|h| h.get("title"))
            .and_then(runs_text)
            .or_else(|| {
                header
                    .and_then(|h| h.get("musicResponsiveHeaderRenderer"))
                    .and_then(|h| h.get("title"))
                    .and_then(header_title)
            })
            .unwrap_or_default();
        let strapline = header
            .and_then(|h| h.get("musicCarouselShelfBasicHeaderRenderer"))
            .and_then(|h| h.get("strapline"))
            .and_then(runs_text);
        let contents_items = shelf
            .get("contents")
            .and_then(|c| c.as_array())
            .cloned()
            .unwrap_or_default();
        let rows_per = shelf
            .get("numItemsPerColumn")
            .and_then(|v| v.as_u64())
            .unwrap_or(4) as u32;
        // List rows become a compact multi-column grid; anything else is big cards.
        let saw_rows = contents_items
            .iter()
            .any(|c| c.get("musicResponsiveListItemRenderer").is_some());
        let mut items = Vec::new();
        let mut kind = crate::models::ShelfKind::Cards;
        if saw_rows {
            kind = crate::models::ShelfKind::Rows(rows_per);
            for content in &contents_items {
                if let Some(t) = content
                    .get("musicResponsiveListItemRenderer")
                    .and_then(row_from_list_item)
                {
                    items.push(t);
                }
            }
        } else {
            for content in &contents_items {
                if let Some(t) = content
                    .get("musicTwoRowItemRenderer")
                    .and_then(card_from_two_row)
                {
                    items.push(t);
                }
            }
        }
        if !items.is_empty() {
            sections.push(crate::models::HomeSection {
                title,
                strapline,
                kind,
                items,
            });
        }
    }
    sections
}

/// One big card (musicTwoRowItemRenderer): song, video, playlist, album, artist or mix.
fn card_from_two_row(t: &serde_json::Value) -> Option<crate::models::TrackMeta> {
    let title = t
        .pointer("/title/runs/0/text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let nav = t.get("navigationEndpoint");
    let watch_id = nav
        .and_then(|n| n.pointer("/watchEndpoint/videoId"))
        .and_then(|v| v.as_str())
        .map(String::from);
    let mix_id = nav
        .and_then(|n| n.pointer("/watchPlaylistEndpoint/playlistId"))
        .and_then(|v| v.as_str())
        .map(String::from);
    let browse_id = nav
        .and_then(|n| n.pointer("/browseEndpoint/browseId"))
        .and_then(|v| v.as_str())
        .map(String::from);
    let subtitle = t
        .pointer("/subtitle/runs")
        .and_then(|r| r.as_array())
        .map(|runs| {
            runs.iter()
                .filter_map(|r| r.get("text").and_then(|v| v.as_str()))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default();
    let cover = first_thumbnails(t);
    // Mixes (watchPlaylistEndpoint) and collections (browse id, VL stripped) are browsable.
    let playlist_id = mix_id.or_else(|| {
        browse_id
            .as_deref()
            .map(|b| b.strip_prefix("VL").unwrap_or(b).to_string())
    });
    if title.is_empty() || (watch_id.is_none() && playlist_id.is_none()) {
        return None;
    }
    Some(crate::models::TrackMeta {
        id: watch_id.unwrap_or_default(),
        title,
        artist: subtitle,
        duration_secs: None,
        cover_url: cover,
        playlist_id,
        ..Default::default()
    })
}

/// One compact list row (musicResponsiveListItemRenderer): song with artists / album /
/// duration, explicit badge, thumbnails.
fn row_from_list_item(item: &serde_json::Value) -> Option<crate::models::TrackMeta> {
    let flex = |i: usize| {
        item.pointer(&format!(
            "/flexColumns/{i}/musicResponsiveListItemFlexColumnRenderer/text"
        ))
    };
    let video_id = item
        .pointer("/playlistItemData/videoId")
        .or_else(|| {
            flex(0).and_then(|t| t.pointer("/runs/0/navigationEndpoint/watchEndpoint/videoId"))
        })
        .and_then(|v| v.as_str())
        .map(String::from)?;
    let title = flex(0).and_then(runs_text).unwrap_or_default();
    let line1 = flex(1).and_then(runs_text).unwrap_or_default();
    let mut parts = line1.split(" \u{2022} ");
    let artist = parts.next().unwrap_or("").trim().to_string();
    let album = parts
        .next()
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty());
    let duration = parse_duration_secs(item);
    let cover = first_thumbnails(item);
    let explicit = item
        .pointer("/badges")
        .and_then(|b| b.as_array())
        .map(|badges| {
            badges.iter().any(|b| {
                b.pointer("/musicInlineBadgeRenderer/icon/iconType")
                    .and_then(|v| v.as_str())
                    == Some("MUSIC_EXPLICIT_BADGE")
            })
        })
        .unwrap_or(false);
    Some(crate::models::TrackMeta {
        id: video_id,
        title,
        artist,
        duration_secs: duration,
        cover_url: cover,
        playlist_id: None,
        album,
        plays: None,
        explicit,
    })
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
        .or_else(|| {
            node.get("run")
                .and_then(|r| r.get("text"))
                .and_then(|t| t.as_str())
                .map(String::from)
                .filter(|t| !t.is_empty())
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
        .pointer("/fixedColumns/0/musicResponsiveListItemFixedColumnRenderer/text/runs/0/text")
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
                ..Default::default()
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
                                                        {"musicResponsiveListItemFixedColumnRenderer":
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

    #[test]
    fn home_fixture_parses_chips_and_both_shelf_kinds() {
        let value: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/home_anon.json"))
                .expect("fixture");
        let feed = parse_home_feed(&value);
        assert!(!feed.chips.is_empty(), "chip cloud missing");
        assert!(!feed.sections.is_empty());
        assert!(
            feed.sections.iter().all(|s| !s.title.is_empty()),
            "untitled shelf (the old 'More' fallback)"
        );
        assert!(
            feed.sections
                .iter()
                .any(|s| s.kind == crate::models::ShelfKind::Cards)
        );
        // Cards carry browsable playlist ids with the VL prefix stripped.
        let browsable = feed
            .sections
            .iter()
            .flat_map(|s| &s.items)
            .find(|t| t.playlist_id.is_some())
            .expect("a browsable card");
        assert!(!browsable.playlist_id.as_deref().unwrap().starts_with("VL"));
    }

    #[test]
    fn playlist_fixture_parses_header_rows_and_totals() {
        let value: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/playlist_chart.json"))
                .expect("fixture");
        let page = parse_playlist_offline("VLRDCLAK5uy_test", &value);
        assert_eq!(page.title, "Classic Easy Rock");
        assert_eq!(page.kind_label, "Playlist");
        assert_eq!(page.year.as_deref(), Some("2026"));
        assert!(
            page.tracks.len() >= 50,
            "expected the full first shelf, got {} rows",
            page.tracks.len()
        );
        let first = &page.tracks[0];
        assert!(!first.id.is_empty());
        assert!(!first.title.is_empty());
        assert!(first.duration_secs.unwrap_or(0.0) > 60.0);
        assert!(page.total_duration_secs > 60.0);
    }

    #[test]
    fn saved_playlists_fixture_keeps_owner_line() {
        let value: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/saved_playlists.json"))
                .expect("fixture");
        let rows = parse_saved_playlists_page(&value);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "Trap");
        // The sidebar line 2 is YouTube's subtitle verbatim.
        assert!(
            rows[0].artist.contains("PixelAsh"),
            "artist={}",
            rows[0].artist
        );
        assert!(rows[0].artist.contains("341 tracks"));
        assert_eq!(rows[0].playlist_id.as_deref(), Some("PLabc123"));
        assert_eq!(rows[1].playlist_id.as_deref(), Some("PLdef456"));
    }

    #[test]
    fn account_fixture_gives_name_and_photo() {
        let value: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/account_menu.json"))
                .expect("fixture");
        let (name, photo) = parse_account_info(&value).expect("account parse");
        assert_eq!(name, "PixelAsh");
        assert_eq!(
            photo.as_deref(),
            Some("https://lh3.googleusercontent.com/a/s544-c")
        );
    }

    #[test]
    fn radio_fixture_reads_queue_and_token() {
        let value: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/radio_queue.json"))
                .expect("fixture");
        let (rows, token) = parse_radio(&value);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "aaa111bbb22");
        assert_eq!(rows[0].artist, "Artist A");
        assert_eq!(rows[0].duration_secs, Some(201.0));
        assert_eq!(rows[1].id, "ccc333ddd44", "wrapper renderer unwraps");
        assert_eq!(rows[1].artist, "Artist B");
        assert_eq!(token.as_deref(), Some("RADIO_NEXT"));
    }
}
