// Shared engine models: what a resolved stream looks like, what search returns.
// UI-free: fastube-ui and fastube-audio both consume these.

/// A YouTube video/song identifier (the 11-char video id).
pub type VideoId = String;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioFormat {
    /// itag 251: webm/opus, 48 kHz
    Opus,
    /// itag 140: m4a/aac, 44.1 kHz
    M4a,
    /// anything else the engine had to settle for
    Other,
}

/// A fully resolved, playable stream.
#[derive(Clone, Debug)]
pub struct StreamInfo {
    pub video_id: VideoId,
    pub title: String,
    pub artist: String,
    pub duration_secs: f64,
    /// Direct googlevideo URL. Treat as a secret: redacted in logs. Expires (typ. hours).
    pub stream_url: String,
    pub format: AudioFormat,
    /// Cover art URLs, best first (maxres, sd, mq).
    pub covers: Vec<String>,
    /// Which resolver produced this (fast path / fallback) - surfaces in engine status.
    pub via: ResolverKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolverKind {
    /// InnerTube + EJS fast path.
    Innertube,
    /// yt-dlp.exe fallback.
    YtDlp,
    /// Already on disk (the downloads store); preferred over streaming.
    Downloaded,
}

#[derive(Clone, Debug, Default)]
pub struct TrackMeta {
    pub id: VideoId,
    pub title: String,
    pub artist: String,
    pub duration_secs: Option<f64>,
    pub cover_url: Option<String>,
    /// Present when the entry is actually a playlist/album, not a single song.
    pub playlist_id: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SearchResults {
    pub songs: Vec<TrackMeta>,
    pub albums: Vec<TrackMeta>,
    pub artists: Vec<TrackMeta>,
    /// Top result (the first card on YTM search), if any.
    pub top: Option<TrackMeta>,
}

/// One home-feed carousel: a titled row of playable songs / browsable playlists.
#[derive(Clone, Debug, Default)]
pub struct HomeSection {
    pub title: String,
    pub items: Vec<TrackMeta>,
}

/// A browsed playlist/album page: header + the first shelf of rows.
/// (Continuations for 2000-row playlists land with the sign-in work.)
#[derive(Clone, Debug, Default)]
pub struct PlaylistPage {
    /// The browse id this page was fetched for (MPREbpf... / VL...).
    pub id: String,
    pub title: String,
    /// Owner + counts line as YouTube renders it.
    pub subtitle: String,
    /// Header art URL (key into the UI art cache).
    pub cover: Option<String>,
    pub tracks: Vec<TrackMeta>,
}

/// Extracts the 11-char video id from any common YouTube URL shape
/// (watch?v=, youtu.be/, music.youtube.com/watch?v=, /shorts/, playlist IDs pass through).
pub fn video_id_from_url(url: &str) -> Option<VideoId> {
    let url = url.trim();
    if url.len() == 11
        && url
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Some(url.to_string()); // already an id
    }
    let find = |key: &str| {
        url.split(['?', '&'])
            .find_map(|q| q.strip_prefix(key))
            .filter(|v| !v.is_empty())
            .map(|v| v.split('&').next().unwrap_or(v).to_string())
    };
    if let Some(id) = find("v=") {
        return Some(id);
    }
    if let Some(rest) = url
        .split("youtu.be/")
        .nth(1)
        .or_else(|| url.split("/shorts/").nth(1))
    {
        let id: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if id.len() == 11 {
            return Some(id);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_ids_from_url_shapes() {
        for url in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ&si=abc",
            "https://youtu.be/dQw4w9WgXcQ",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "youtube.com/watch?t=1&v=dQw4w9WgXcQ",
            "dQw4w9WgXcQ",
        ] {
            assert_eq!(
                video_id_from_url(url).as_deref(),
                Some("dQw4w9WgXcQ"),
                "url: {url}"
            );
        }
    }

    #[test]
    fn rejects_non_ids() {
        assert_eq!(video_id_from_url("https://example.com"), None);
        assert_eq!(video_id_from_url(""), None);
    }
}
