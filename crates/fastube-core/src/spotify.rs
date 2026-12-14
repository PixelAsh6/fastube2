// Spotify playlist import (M7): sp_dc cookie -> access token -> playlist tracks, then a
// search-based match engine against YouTube Music. Confident matches transfer
// automatically; doubtful ones are skipped and reported (review UI is M7 polish).
// Transfer creates a PRIVATE YouTube Music playlist (playlist/create) and adds songs in
// batches (browse/edit_playlist, ACTION_ADD_VIDEO with dedupe-skip so duplicates land once).

use crate::http;
use crate::innertube;
use crate::models::TrackMeta;

pub struct SpotifyTrack {
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
}

pub struct SpotifyPlaylist {
    pub name: String,
    pub tracks: Vec<SpotifyTrack>,
}

/// Playlist id from a URL (open.spotify.com/playlist/<id>?...), a spotify:playlist: uri,
/// or a bare 22-char id.
pub fn playlist_id_from_link(link: &str) -> Option<String> {
    let link = link.trim();
    if link.len() == 22 && link.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Some(link.to_string());
    }
    if let Some(rest) = link.split("/playlist/").nth(1) {
        let id: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        if id.len() == 22 {
            return Some(id);
        }
    }
    if let Some(rest) = link.split("spotify:playlist:").nth(1) {
        let id: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        if id.len() == 22 {
            return Some(id);
        }
    }
    None
}

/// Bearer token from the sp_dc session cookie.
fn access_token(sp_dc: &str) -> Result<String, String> {
    let resp = http::agent()
        .get("https://open.spotify.com/get_access_token?reason=transport&productType=embed")
        .set("Cookie", &format!("sp_dc={sp_dc}"))
        .call()
        .map_err(|e| format!("spotify token: {e}"))?;
    let value: serde_json::Value = resp.into_json().map_err(|e| format!("token json: {e}"))?;
    value
        .get("accessToken")
        .and_then(|t| t.as_str())
        .map(String::from)
        .ok_or_else(|| "spotify returned no access token (sp_dc expired?)".into())
}

/// Playlist name + all track pages.
pub fn fetch_playlist(link_or_id: &str, sp_dc: &str) -> Result<SpotifyPlaylist, String> {
    let id = playlist_id_from_link(link_or_id).ok_or("not a Spotify playlist link/id")?;
    let token = access_token(sp_dc)?;
    let mut name = String::new();
    let mut tracks = Vec::new();
    let mut offset = 0usize;
    loop {
        let url =
            format!("https://api.spotify.com/v1/playlists/{id}/tracks?limit=100&offset={offset}");
        let resp = http::agent()
            .get(&url)
            .set("Authorization", &format!("Bearer {token}"))
            .call()
            .map_err(|e| format!("spotify tracks: {e}"))?;
        let value: serde_json::Value = resp.into_json().map_err(|e| format!("tracks json: {e}"))?;
        if name.is_empty() {
            name = value
                .pointer("/items/0/track/name") // placeholder; real name comes from the header call
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string();
        }
        let items = value
            .get("items")
            .and_then(|i| i.as_array())
            .cloned()
            .unwrap_or_default();
        let fetched = items.len();
        for item in &items {
            let track = item.get("track").unwrap_or(&serde_json::Value::Null);
            let title = track
                .get("name")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string();
            if title.is_empty() {
                continue; // local/unresolved spotify entries
            }
            let artist = track
                .get("artists")
                .and_then(|a| a.as_array())
                .and_then(|a| a.first())
                .and_then(|a| a.get("name"))
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_string();
            let duration_ms = track
                .get("duration_ms")
                .and_then(|d| d.as_u64())
                .unwrap_or(0);
            tracks.push(SpotifyTrack {
                title,
                artist,
                duration_ms,
            });
        }
        if fetched < 100 {
            break;
        }
        offset += 100;
    }
    // Playlist metadata endpoint for the real name.
    let meta_url = format!("https://api.spotify.com/v1/playlists/{id}?fields=name");
    if let Ok(resp) = http::agent()
        .get(&meta_url)
        .set("Authorization", &format!("Bearer {token}"))
        .call()
        && let Ok(value) = resp.into_json::<serde_json::Value>()
        && let Some(n) = value.get("name").and_then(|n| n.as_str())
    {
        name = n.to_string();
    }
    Ok(SpotifyPlaylist { name, tracks })
}

/// Match quality against YouTube Music search results.
pub enum MatchResult {
    Confident(TrackMeta),
    Doubtful(Vec<TrackMeta>),
    NotFound,
}

/// Search + score. Confident = title matches and the artist line contains the Spotify
/// artist and duration within 3 s; otherwise results become doubtful candidates.
pub fn match_track(sp: &SpotifyTrack) -> Result<MatchResult, String> {
    let query = format!("{} {}", sp.title, sp.artist);
    let results = innertube::search_songs(&query)?;
    if results.songs.is_empty() {
        return Ok(MatchResult::NotFound);
    }
    let sp_dur = sp.duration_ms as f64 / 1000.0;
    let title_lc = sp.title.to_lowercase();
    let artist_lc = sp.artist.to_lowercase();
    let mut candidates = Vec::new();
    for song in &results.songs {
        let title_hit = song.title.to_lowercase() == title_lc
            || song.title.to_lowercase().contains(&title_lc)
            || title_lc.contains(&song.title.to_lowercase());
        let artist_hit = artist_lc.is_empty()
            || song.artist.to_lowercase().contains(&artist_lc)
            || artist_lc.contains(&song.artist.to_lowercase());
        let dur_delta = match song.duration_secs {
            Some(d) => (d - sp_dur).abs(),
            None => f64::INFINITY,
        };
        if title_hit && artist_hit && dur_delta < 3.0 {
            return Ok(MatchResult::Confident(song.clone()));
        }
        if title_hit {
            candidates.push(song.clone());
        }
    }
    if candidates.is_empty() {
        Ok(MatchResult::NotFound)
    } else {
        Ok(MatchResult::Doubtful(candidates))
    }
}

// ---------- transfer ----------

pub enum TransferEvent {
    /// (index, total, matched, doubtful, not_found, current track title)
    Progress(usize, usize, usize, usize, usize, String),
    /// Track + the top candidates for the review UI (first 5).
    Doubtful {
        track_title: String,
        track_artist: String,
        candidates: Vec<TrackMeta>,
    },
    Done(String, String), // playlist id, name
    /// Review picks applied to the playlist (count).
    ReviewApplied(usize),
    Failed(String),
}

#[derive(Clone, Copy)]
pub struct TransferStats {
    pub matched: usize,
    pub doubtful: usize,
    pub not_found: usize,
}

pub struct TransferHandle {
    pub cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// Runs the whole import on a worker thread: match every track, batch-add confident
/// ones (25 per edit_playlist call). Cancel stops before the next track.
pub fn run_transfer(
    playlist: SpotifyPlaylist,
    sp_dc_unused: &str,
    events: std::sync::mpsc::Sender<TransferEvent>,
) -> TransferHandle {
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let cancel_thread = cancel.clone();
    let total = playlist.tracks.len();
    let name = playlist.name.clone();
    let _ = sp_dc_unused;
    std::thread::Builder::new()
        .name("fastube-transfer".into())
        .spawn(move || {
            let mut matched_ids: Vec<String> = Vec::new();
            let mut stats = TransferStats {
                matched: 0,
                doubtful: 0,
                not_found: 0,
            };
            for (i, track) in playlist.tracks.iter().enumerate() {
                if cancel_thread.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = events.send(TransferEvent::Failed("cancelled".into()));
                    return;
                }
                let _ = events.send(TransferEvent::Progress(
                    i,
                    total,
                    stats.matched,
                    stats.doubtful,
                    stats.not_found,
                    track.title.clone(),
                ));
                match match_track(track) {
                    Ok(MatchResult::Confident(meta)) => {
                        matched_ids.push(meta.id.clone());
                        stats.matched += 1;
                    }
                    Ok(MatchResult::Doubtful(candidates)) => {
                        stats.doubtful += 1;
                        let _ = events.send(TransferEvent::Doubtful {
                            track_title: track.title.clone(),
                            track_artist: track.artist.clone(),
                            candidates: candidates.iter().take(5).cloned().collect(),
                        });
                    }
                    Ok(MatchResult::NotFound) => stats.not_found += 1,
                    Err(e) => {
                        let _ = events.send(TransferEvent::Failed(format!("search: {e}")));
                        return;
                    }
                }
                // Rate-limit friendliness: one search per ~300 ms keeps under the
                // InnerTube burst limits during long imports.
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            if matched_ids.is_empty() {
                let _ = events.send(TransferEvent::Failed("no confident matches".into()));
                return;
            }
            // Create the PRIVATE playlist with the first batch, then add the rest.
            let first_batch: Vec<String> = matched_ids.iter().take(25).cloned().collect();
            let playlist_id =
                match innertube::create_playlist(&name, "Imported from Spotify", &first_batch) {
                    Ok(id) => id,
                    Err(e) => {
                        let _ = events.send(TransferEvent::Failed(format!("create: {e}")));
                        return;
                    }
                };
            for batch in matched_ids.chunks(25).skip(1) {
                if cancel_thread.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = events.send(TransferEvent::Failed("cancelled".into()));
                    return;
                }
                if let Err(e) = innertube::add_playlist_items(&playlist_id, batch) {
                    let _ = events.send(TransferEvent::Failed(format!("add: {e}")));
                    return;
                }
            }
            let _ = events.send(TransferEvent::Done(playlist_id, name));
        })
        .expect("transfer thread");
    TransferHandle { cancel }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_playlist_ids_from_link_shapes() {
        for link in [
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=abc",
            "spotify:playlist:37i9dQZF1DXcBWIGoYBM5M",
            "37i9dQZF1DXcBWIGoYBM5M",
        ] {
            assert_eq!(
                playlist_id_from_link(link).as_deref(),
                Some("37i9dQZF1DXcBWIGoYBM5M"),
                "link: {link}"
            );
        }
        assert_eq!(
            playlist_id_from_link("https://open.spotify.com/album/x"),
            None
        );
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

    #[test]
    fn urlencode_escapes_offline() {
        assert_eq!(urlencode("a b&c"), "a%20b%26c");
    }
}
