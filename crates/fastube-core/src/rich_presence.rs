// Discord Rich Presence (M10): JSON frames over the local Discord IPC pipe. No RPC
// crate - the protocol is a length-prefixed JSON line stream on \\.\pipe\discord-ipc-<n>.
// Inert without a client id: the UI hands us updates only when the user configured one
// (Settings > Connections). Timestamps drive the "elapsed / remaining" ticker; artwork
// uses the track's cover URL (Discord proxies it for whitelisted apps; asset keys are
// the REVISIT once a FasTUBE Discord application exists).

use std::io::{Read, Write};
use std::sync::mpsc::Sender;
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_CLIENT_ID: &str = ""; // set by the user in Settings > Connections

/// One presence update. position/duration drive timestamps (start = now - position).
#[derive(Clone, Debug)]
pub struct PresenceUpdate {
    pub details: String, // track title
    pub state: String,   // artist
    pub cover_url: String,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub playing: bool,
}

/// Clears the presence (paused state keeps details; closing the pipe clears it).
#[derive(Clone, Debug)]
pub enum PresenceEvent {
    Update(PresenceUpdate),
    Clear,
}

// ---------- framing (pure, tested) ----------

/// op(LE u32) + len(LE u32) + json payload.
pub fn encode_frame(op: u32, json: &str) -> Vec<u8> {
    let mut buf = Vec::with_capacity(8 + json.len());
    buf.extend_from_slice(&op.to_le_bytes());
    buf.extend_from_slice(&(json.len() as u32).to_le_bytes());
    buf.extend_from_slice(json.as_bytes());
    buf
}

pub struct DecodedFrame {
    pub op: u32,
    pub json: String,
}

pub fn decode_frame(bytes: &[u8]) -> Option<(DecodedFrame, usize)> {
    if bytes.len() < 8 {
        return None;
    }
    let op = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let len = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    if bytes.len() < 8 + len {
        return None;
    }
    let json = String::from_utf8_lossy(&bytes[8..8 + len]).into_owned();
    Some((DecodedFrame { op, json }, 8 + len))
}

pub fn handshake_json(client_id: &str, nonce: &str) -> String {
    // op 0 (HANDSHAKE) carries the URI-style payload.
    serde_json::json!({
        "v": 1,
        "client_id": client_id,
        "nonce": nonce,
    })
    .to_string()
}

pub fn set_activity_json(update: &PresenceUpdate, nonce: &str) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let start = now.saturating_sub(update.position_secs.round() as u64);
    let mut timestamps = serde_json::Map::new();
    timestamps.insert("start".into(), start.into());
    if update.duration_secs > 0.0 {
        timestamps.insert(
            "end".into(),
            (start + update.duration_secs.round() as u64).into(),
        );
    }
    let mut activity = serde_json::Map::new();
    activity.insert("details".into(), update.details.clone().into());
    activity.insert("state".into(), update.state.clone().into());
    activity.insert("timestamps".into(), timestamps.into());
    if !update.cover_url.is_empty() {
        activity.insert(
            "assets".into(),
            serde_json::json!({ "large_image": update.cover_url, "large_text": update.details }),
        );
    }
    if !update.playing {
        activity.insert("assets_small_placeholder".into(), serde_json::Value::Null);
    }
    serde_json::json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": std::process::id(), "activity": activity },
        "nonce": nonce,
    })
    .to_string()
}

pub fn pipe_path(attempt: u32) -> String {
    format!(r"\\.\pipe\discord-ipc-{attempt}")
}

// ---------- worker ----------

/// Spawns the presence worker. Send Clear/Update; reconnects opportunistically when
/// Discord is not running (pipe opens fail) - one retry per update, no busy loop.
pub fn start_worker(client_id: String) -> Result<Sender<PresenceEvent>, String> {
    let (tx, rx) = std::sync::mpsc::channel::<PresenceEvent>();
    std::thread::Builder::new()
        .name("fastube-rpc".into())
        .spawn(move || {
            let mut nonce: u64 = 1;
            loop {
                match rx.recv() {
                    Ok(event) => match event {
                        PresenceEvent::Clear => {
                            // Discord clears presence when the pipe closes; drop it.
                            continue;
                        }
                        PresenceEvent::Update(update) => {
                            send_update(&client_id, &mut nonce, &update);
                        }
                    },
                    Err(_) => break, // UI dropped the sender: worker exits.
                }
            }
        })
        .map_err(|e| format!("rpc thread: {e}"))?;
    Ok(tx)
}

fn send_update(client_id: &str, nonce: &mut u64, update: &PresenceUpdate) {
    let Ok(mut pipe) = open_discord_pipe() else {
        return; // Discord not running; skip silently.
    };
    *nonce += 1;
    let hs = handshake_json(client_id, &nonce.to_string());
    if pipe.write_all(&encode_frame(0, &hs)).is_err() {
        return;
    }
    let _ = pipe.flush();
    // Consume the handshake reply (best effort; some builds send READY).
    let mut scratch = [0u8; 4096];
    let _ = pipe.read(&mut scratch);
    let payload = set_activity_json(update, &nonce.to_string());
    let _ = pipe.write_all(&encode_frame(1, &payload));
    let _ = pipe.flush();
    let _ = pipe.read(&mut scratch);
    // Pipe drops here: Discord clears on close, so short-lived connections are fine
    // for SET_ACTIVITY (this matches how lightweight clients behave).
}

fn open_discord_pipe() -> std::io::Result<std::fs::File> {
    for attempt in 0..10 {
        // std File OpenOptions on a named pipe works for byte-mode pipes.
        if let Ok(f) = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe_path(attempt))
        {
            return Ok(f);
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "discord pipe not found",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_roundtrip_length_prefixed() {
        let json = r#"{"v":1,"client_id":"abc"}"#;
        let bytes = encode_frame(0, json);
        let (decoded, consumed) = decode_frame(&bytes).unwrap();
        assert_eq!(decoded.op, 0);
        assert_eq!(decoded.json, json);
        assert_eq!(consumed, bytes.len());
        assert!(decode_frame(&bytes[..7]).is_none()); // short header
        assert!(decode_frame(&bytes[..bytes.len() - 1]).is_none()); // truncated body
    }

    #[test]
    fn activity_json_has_timestamps_and_details() {
        let update = PresenceUpdate {
            details: "Song".into(),
            state: "Artist".into(),
            cover_url: "https://example.com/c.jpg".into(),
            position_secs: 30.0,
            duration_secs: 210.0,
            playing: true,
        };
        let json = set_activity_json(&update, "n1");
        assert!(json.contains("SET_ACTIVITY"));
        assert!(json.contains("\"start\""));
        assert!(json.contains("\"end\""));
        assert!(json.contains("large_image"));
        assert!(json.contains("Song"));
    }

    #[test]
    fn handshake_carries_client_id() {
        let json = handshake_json("cid123", "n1");
        assert!(json.contains("cid123"));
        assert!(json.contains("\"v\":1"));
    }

    #[test]
    fn pipe_paths_iterate() {
        assert!(pipe_path(0).ends_with("discord-ipc-0"));
        assert!(pipe_path(9).ends_with("discord-ipc-9"));
    }
}
