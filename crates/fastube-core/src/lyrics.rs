// LRCLIB lyrics client + LRC parser (M5). Line timestamps standard LRC; word timestamps
// are the A2 extension (<mm:ss.xx> inline tags, LRCLIB "lyricsfile" when hasWordSync).
// Politeness per lrclib.net docs: a real User-Agent, and 429 Retry-After honored.

use crate::http;

const BASE: &str = "https://lrclib.net/api";
// LRCLIB asks clients to identify themselves (the shared engine agent stays Firefox).
const UA: &str = "FasTUBE/0.1 (github.com/PixelAsh6/fastube2)";

#[derive(Clone)]
pub struct LyricWord {
    pub start: f64,
    pub text: String,
}

#[derive(Clone)]
pub struct LyricLine {
    pub start: f64,
    /// None for the last line / unsynced text.
    pub end: Option<f64>,
    pub text: String,
    /// Present only when word timings exist (karaoke fill).
    pub words: Vec<LyricWord>,
}

#[derive(Clone)]
pub struct Lyrics {
    pub lines: Vec<LyricLine>,
    /// True when timestamps exist (synced highlight); false = static text block.
    pub synced: bool,
    pub instrumental: bool,
}

/// Fetches the best match for the track. Returns None when nothing fits (caller falls
/// back to plain title display).
pub fn get_lyrics(
    track: &str,
    artist: &str,
    album: &str,
    duration_secs: Option<f64>,
) -> Result<Option<Lyrics>, String> {
    let duration_query = duration_secs
        .map(|d| format!("&duration={}", d.round() as u64))
        .unwrap_or_default();
    let url = format!(
        "{BASE}/get?track_name={}&artist_name={}&album_name={}{}",
        urlencode(track),
        urlencode(artist),
        urlencode(album),
        duration_query
    );
    match http::agent().get(&url).set("User-Agent", UA).call() {
        Ok(resp) => {
            let value: serde_json::Value = resp
                .into_json()
                .map_err(|e| format!("lrclib decode: {e}"))?;
            Ok(lyrics_from_json(&value))
        }
        // 404 = no match is a normal outcome, not an error.
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(ureq::Error::Status(429, resp)) => {
            let wait = resp
                .header("Retry-After")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(2);
            Err(format!("lrclib rate limited (retry after {wait}s)"))
        }
        Err(e) => Err(format!("lrclib get: {e}")),
    }
}

/// Fuzzy search when the exact get misses (caller picks the closest duration).
pub fn search_lyrics(query: &str) -> Result<Vec<serde_json::Value>, String> {
    let url = format!("{BASE}/search?q={}", urlencode(query));
    let resp = http::agent()
        .get(&url)
        .set("User-Agent", UA)
        .call()
        .map_err(|e| format!("lrclib search: {e}"))?;
    resp.into_json()
        .map_err(|e| format!("lrclib search decode: {e}"))
}

fn lyrics_from_json(value: &serde_json::Value) -> Option<Lyrics> {
    let instrumental = value
        .get("instrumental")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let synced_text = value
        .get("syncedLyrics")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty());
    if let Some(text) = synced_text {
        let parsed = parse_lrc(text);
        if !parsed.lines.is_empty() {
            return Some(parsed);
        }
    }
    let plain = value
        .get("plainLyrics")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty());
    if instrumental {
        return Some(Lyrics {
            lines: Vec::new(),
            synced: false,
            instrumental: true,
        });
    }
    plain.map(|text| Lyrics {
        lines: text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| LyricLine {
                start: 0.0,
                end: None,
                text: l.to_string(),
                words: Vec::new(),
            })
            .collect(),
        synced: false,
        instrumental: false,
    })
}

/// Parses standard LRC plus the A2 word-tag extension.
pub fn parse_lrc(text: &str) -> Lyrics {
    let mut lines = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut start = None;
        // Leading [mm:ss.xx] (possibly several metadata tags - skip non-time ones).
        while let Some(close) = rest.find(']') {
            let tag = &rest[1..close.min(rest.len().saturating_sub(1)).max(1)];
            match parse_timestamp(tag) {
                Some(ts) => {
                    start = Some(ts);
                    rest = rest[close + 1..].trim_start();
                    break;
                }
                None => {
                    // Metadata tag like [ar:] / [ti:] - skip it and try the next bracket.
                    rest = rest[close + 1..].trim_start();
                }
            }
        }
        let Some(start) = start else { continue };
        let (clean, words) = split_word_tags(rest, start);
        lines.push(LyricLine {
            start,
            end: None,
            text: clean,
            words,
        });
    }
    lines.sort_by(|a, b| a.start.total_cmp(&b.start));
    for i in 0..lines.len().saturating_sub(1) {
        lines[i].end = Some(lines[i + 1].start);
    }
    Lyrics {
        synced: !lines.is_empty(),
        lines,
        instrumental: false,
    }
}

/// Splits inline <mm:ss.xx>word tags; returns (plain text, words). Without tags the
/// whole line is one word block.
fn split_word_tags(text: &str, line_start: f64) -> (String, Vec<LyricWord>) {
    if !text.contains('<') {
        return (
            text.trim().to_string(),
            text.is_empty().then(Vec::new).unwrap_or_default(),
        );
    }
    let mut words = Vec::new();
    let mut clean = String::new();
    let mut rest = text;
    let mut pending_start = line_start;
    while let Some(open) = rest.find('<') {
        // find() is relative to the slice; close must be offset back into rest coords.
        let Some(rel) = rest[open..].find('>') else {
            break;
        };
        let close = open + rel;
        if let Some(ts) = parse_timestamp(rest[open + 1..close].trim()) {
            let before = rest[..open].trim().to_string();
            if !before.is_empty() {
                clean.push_str(&before);
                clean.push(' ');
                words.push(LyricWord {
                    start: pending_start,
                    text: before,
                });
            }
            pending_start = ts;
            rest = &rest[close + 1..];
        } else {
            // A literal '<' - keep it as text and continue after it.
            clean.push_str(&rest[..open + 1]);
            rest = &rest[open + 1..];
        }
    }
    let tail = rest.trim().to_string();
    if !tail.is_empty() {
        clean.push_str(&tail);
        words.push(LyricWord {
            start: pending_start,
            text: tail,
        });
    }
    (clean.trim().to_string(), words)
}

fn parse_timestamp(tag: &str) -> Option<f64> {
    // mm:ss(.xx|:xx)
    let (mins, secs) = tag.split_once(':')?;
    if mins.trim().is_empty() {
        return None;
    }
    let minutes: f64 = mins.trim().parse().ok()?;
    let seconds = match secs.split_once('.') {
        Some((s, frac)) => {
            let base: f64 = s.trim().parse().ok()?;
            let digits = frac.trim();
            let scale = match digits.len() {
                1 => 10.0,
                2 => 100.0,
                3 => 1000.0,
                _ => return None,
            };
            let fraction: f64 = digits.parse().ok()?;
            base + fraction / scale
        }
        None => secs.trim().parse().ok()?,
    };
    Some(minutes * 60.0 + seconds)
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
    fn parses_line_lrc_and_orders() {
        let text = "[00:10.00]second line\n[00:02.50]first line\n[ar:Someone]\n[00:15]third";
        let lrc = parse_lrc(text);
        assert!(lrc.synced);
        assert_eq!(lrc.lines.len(), 3);
        assert!((lrc.lines[0].start - 2.5).abs() < 1e-9);
        assert_eq!(lrc.lines[0].text, "first line");
        assert!((lrc.lines[0].end.unwrap() - 10.0).abs() < 1e-9);
        assert!((lrc.lines[1].start - 10.0).abs() < 1e-9);
        assert_eq!(lrc.lines[2].end, None); // last line
    }

    #[test]
    fn parses_word_tags() {
        let text = "[00:05.00]<00:05.00>Hello <00:05.80>cruel <00:06.50>world";
        let lrc = parse_lrc(text);
        let line = &lrc.lines[0];
        assert_eq!(line.text, "Hello cruel world");
        assert_eq!(line.words.len(), 3);
        assert_eq!(line.words[0].text, "Hello");
        assert!((line.words[2].start - 6.5).abs() < 1e-9);
    }

    #[test]
    fn timestamps_all_shapes() {
        assert!((parse_timestamp("1:02.5").unwrap() - 62.5).abs() < 1e-9);
        assert!((parse_timestamp("0:03.250").unwrap() - 3.25).abs() < 1e-9);
        assert!((parse_timestamp("12:34").unwrap() - 754.0).abs() < 1e-9);
        assert!(parse_timestamp("ar:artist").is_none());
        assert!(parse_timestamp("").is_none());
    }

    #[test]
    fn urlencoding_escapes_spaces() {
        assert_eq!(urlencode("a b&c"), "a%20b%26c");
    }
}
