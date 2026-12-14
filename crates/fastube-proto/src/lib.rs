// fastube-proto: the wire layer shared by the LAN remote, group listening and the relay.
// Pure data + validation + sync math: NO I/O here, everything else builds on it (fuzzed
// at M8 exit per the plan).

use serde::{Deserialize, Serialize};

/// Hard cap on any frame (JSON bytes) before validation rejects it. Trust boundary:
/// guests can push arbitrary bytes at the socket, so size comes before parse.
pub const MAX_FRAME_BYTES: usize = 64 * 1024;

/// Control frames phone->PC and PC->phone. Kept deliberately small; state snapshots
/// carry the queue so guests can render without extra round trips.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "t", content = "v")]
pub enum Frame {
    // transport
    Play,
    Pause,
    Next,
    Previous,
    Seek {
        position_secs: f64,
    },
    Volume {
        percent: i32,
    },
    // queue
    QueueAdd {
        video_id: String,
        title: String,
        artist: String,
    },
    JumpQueue {
        index: usize,
    },
    // sync / liveness
    Ping {
        nonce: u64,
        t1: f64,
    },
    Pong {
        nonce: u64,
        t1: f64,
        t2: f64,
    },
    /// Guest announces itself (id is client-chosen; the host dedupes).
    Join {
        id: String,
        name: String,
    },
    /// Full state push from the host (periodic + on change).
    Snapshot {
        /// The current track's video id so in-sync guests can resolve + play locally.
        video_id: String,
        playing: bool,
        position_secs: f64,
        duration_secs: f64,
        title: String,
        artist: String,
        queue: Vec<QueueEntry>,
        /// Member display names, host first.
        members: Vec<String>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct QueueEntry {
    pub video_id: String,
    pub title: String,
    pub artist: String,
}

/// Validates size, then decodes. The single entry point every socket uses so no
/// caller can skip the cap.
pub fn decode(bytes: &[u8]) -> Result<Frame, ProtoError> {
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(ProtoError::TooLarge);
    }
    serde_json::from_slice(bytes).map_err(|_| ProtoError::Malformed)
}

pub fn encode(frame: &Frame) -> Result<Vec<u8>, ProtoError> {
    let bytes = serde_json::to_vec(frame).map_err(|_| ProtoError::Malformed)?;
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(ProtoError::TooLarge);
    }
    Ok(bytes)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtoError {
    TooLarge,
    Malformed,
}

/// 6-character room code without ambiguous glyphs (0/O, 1/I/L removed).
pub const ROOM_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
pub const ROOM_CODE_LEN: usize = 6;

pub fn generate_room_code(seed: u64) -> String {
    let mut x = seed | 1; // xorshift stays non-zero
    let mut code = String::with_capacity(ROOM_CODE_LEN);
    for _ in 0..ROOM_CODE_LEN {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        code.push(ROOM_ALPHABET[(x % ROOM_ALPHABET.len() as u64) as usize] as char);
    }
    code
}

pub fn valid_room_code(code: &str) -> bool {
    code.len() == ROOM_CODE_LEN
        && code
            .bytes()
            .all(|b| ROOM_ALPHABET.contains(&b.to_ascii_uppercase()))
}

/// Ping-based clock offset (host timestamps t2 at receipt, replies t3; guest computes):
/// offset ~= ((t2 - t1) + (t3 - t4)) / 2 in the host's clock domain. The guest supplies
/// t1 (send) and t4 (receive); positive offset = host clock ahead of guest.
pub fn clock_offset(t1: f64, t2: f64, t3: f64, t4: f64) -> f64 {
    ((t2 - t1) + (t3 - t4)) / 2.0
}

/// The plan's in-sync threshold: guests re-seek when the drift exceeds this.
pub const RESEEK_THRESHOLD_SECS: f64 = 0.35;

pub fn should_reseek(host_pos: f64, guest_pos: f64) -> bool {
    (host_pos - guest_pos).abs() > RESEEK_THRESHOLD_SECS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_roundtrip_through_json() {
        let frames = [
            Frame::Play,
            Frame::Seek {
                position_secs: 42.5,
            },
            Frame::Snapshot {
                video_id: "abc".into(),
                playing: true,
                position_secs: 1.0,
                duration_secs: 200.0,
                title: "Song".into(),
                artist: "Artist".into(),
                queue: vec![QueueEntry {
                    video_id: "abc".into(),
                    title: "T".into(),
                    artist: "A".into(),
                }],
                members: vec!["host".into(), "phone".into()],
            },
        ];
        for f in frames {
            let bytes = encode(&f).unwrap();
            assert_eq!(decode(&bytes).unwrap(), f);
        }
    }

    #[test]
    fn oversized_frames_rejected_before_parse() {
        let junk = vec![b'a'; MAX_FRAME_BYTES + 1];
        assert_eq!(decode(&junk), Err(ProtoError::TooLarge));
    }

    #[test]
    fn malformed_frames_rejected() {
        assert_eq!(decode(b"{not json"), Err(ProtoError::Malformed));
        assert_eq!(decode(br#"{"t":"Kill","v":1}"#), Err(ProtoError::Malformed));
    }

    #[test]
    fn room_codes_shape_and_generation() {
        let a = generate_room_code(12345);
        let b = generate_room_code(99999);
        assert_ne!(a, b);
        for code in [a, b] {
            assert!(valid_room_code(&code));
        }
        assert!(!valid_room_code("OO0III")); // excluded glyphs
        assert!(!valid_room_code("ABC")); // wrong length
        assert!(valid_room_code("ABCDEF"));
    }

    #[test]
    fn clock_offset_math_and_reseek_threshold() {
        // Guest sends t1=0, host receives t2=1, replies t3=2, guest receives t4=3
        // -> symmetric 1 s delay, offset 0.
        assert!((clock_offset(0.0, 1.0, 2.0, 3.0)).abs() < 1e-9);
        // Host clock 0.5 s ahead: t2=1.5, t3=2.5 -> offset +0.5.
        assert!((clock_offset(0.0, 1.5, 2.5, 3.0) - 0.5).abs() < 1e-9);
        assert!(!should_reseek(10.0, 10.2)); // within 350 ms
        assert!(should_reseek(10.0, 10.5)); // beyond
    }
}
