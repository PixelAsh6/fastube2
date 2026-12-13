// Routes, navigation history, the demo playback clock, toasts and fixtures.

use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Route {
    Home,
    Explore,
    Library,
    Playlist,
    Search,
}

pub fn history_push(history: &mut Vec<Route>, pos: &mut usize, route: Route) {
    history.truncate(*pos + 1);
    history.push(route);
    *pos = history.len() - 1;
}

/// Demo clock: the playing position derives from wall time so the UI ticks without a real
/// audio engine (M2 wires the real one).
pub struct Clock {
    pub dur: f64,
    base_pos: f64,
    base_at: Option<Instant>,
}

impl Clock {
    pub fn new(dur: f64, start_at: f64) -> Self {
        Self {
            dur,
            base_pos: start_at,
            base_at: Some(Instant::now()),
        }
    }

    pub fn playing(&self) -> bool {
        self.base_at.is_some()
    }

    pub fn position(&self) -> f64 {
        match self.base_at {
            Some(t) => (self.base_pos + t.elapsed().as_secs_f64()).min(self.dur),
            None => self.base_pos,
        }
    }

    pub fn set_playing(&mut self, playing: bool) {
        let pos = self.position();
        self.base_pos = pos;
        self.base_at = playing.then(Instant::now);
    }

    pub fn seek(&mut self, pos: f64) {
        self.base_pos = pos.clamp(0., self.dur);
        self.base_at = self.base_at.map(|_| Instant::now());
    }

    pub fn toggle(&mut self) {
        self.set_playing(!self.playing());
    }
}

pub struct Toast {
    pub text: String,
    pub at: Instant,
}

// ---------- fixtures (wireframe data; the real catalog lands in M3/M4) ----------

#[derive(Clone)]
pub struct Track {
    pub title: &'static str,
    pub artist: &'static str,
    pub album: &'static str,
    pub date: &'static str,
    pub dur: &'static str,
    pub explicit: bool,
    pub art: u32,
}

#[rustfmt::skip]
pub fn tracks() -> Vec<Track> {
    let hues = [0x1d4e89, 0x6d1a1a, 0x1a3a1a, 0x2b1a4d, 0x4d3800, 0x111111, 0x560a0a, 0x0b3d3b];
    vec![
        Track { title: "All Hope Is Gone", artist: "Slipknot", album: "All Hope Is Gone", date: "Jan 29, 2024", dur: "4:38", explicit: true, art: hues[0] },
        Track { title: "All Out Life", artist: "Slipknot", album: "All Out Life", date: "Jan 29, 2024", dur: "5:58", explicit: false, art: hues[1] },
        Track { title: "Psychosocial", artist: "Slipknot", album: "All Hope Is Gone", date: "Jan 29, 2024", dur: "4:34", explicit: true, art: hues[2] },
        Track { title: "Unsainted", artist: "Slipknot", album: "We Are Not Your Kind", date: "Mar 9, 2024", dur: "4:18", explicit: true, art: hues[3] },
        Track { title: "Memento Mori", artist: "Lamb of God", album: "Lamb of God", date: "Feb 4, 2024", dur: "5:42", explicit: false, art: hues[4] },
        Track { title: "Blinded", artist: "As I Lay Dying", album: "Shaped By Fire", date: "Jan 29, 2024", dur: "3:55", explicit: false, art: hues[5] },
        Track { title: "The Devil in I", artist: "Slipknot", album: ".5: The Gray Chapter", date: "Jan 29, 2024", dur: "4:12", explicit: true, art: hues[6] },
        Track { title: "Before I Forget", artist: "Slipknot", album: "Vol. 3", date: "Jan 29, 2024", dur: "4:17", explicit: true, art: hues[7] },
        Track { title: "Eye Of The Storm", artist: "Watt White", album: "Dare Anything EP", date: "Mar 27, 2025", dur: "3:36", explicit: false, art: hues[0] },
        Track { title: "Bury the Light", artist: "Casey Edwards", album: "Devil May Cry", date: "Mar 27, 2025", dur: "6:23", explicit: false, art: hues[1] },
        Track { title: "Night Witches", artist: "Sabaton", album: "Heroes", date: "Jan 29, 2024", dur: "3:02", explicit: false, art: hues[2] },
    ]
}

#[derive(Clone)]
pub struct PlaylistRow {
    pub name: &'static str,
    pub owner: &'static str,
    pub meta: &'static str,
    pub art: u32,
}

#[rustfmt::skip]
pub fn playlists() -> Vec<PlaylistRow> {
    let hues = [0x2b1a4d, 0x1d4e89, 0x4d3800, 0x1a3a1a, 0x6d1a1a];
    let names = [
        ("Trap", "341 tracks"),
        ("Vremuri Bune", "287 tracks"),
        ("Vremuri Bune", "270 tracks"),
        ("Electro & H4rd$style", "416 tracks"),
        ("Ash | Metal & Breakcore", "1,583 tracks"),
    ];
    names
        .iter()
        .enumerate()
        .map(|(i, (n, m))| PlaylistRow { name: n, owner: "PixelAsh", meta: m, art: hues[i % hues.len()] })
        .collect()
}

pub const MOODS: [&str; 10] = [
    "Energize",
    "Relax",
    "Feel good",
    "Party",
    "Commute",
    "Workout",
    "Romance",
    "Sad",
    "Focus",
    "Sleep",
];

pub const NOW_PLAYING: (&str, &str) = (
    "The Edge of the World",
    "Dragonforce - Reaching into Infinity",
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_push_truncates_forward_entries() {
        let mut h = vec![Route::Home, Route::Explore, Route::Library];
        let mut pos = 1;
        history_push(&mut h, &mut pos, Route::Playlist);
        assert_eq!(h, vec![Route::Home, Route::Explore, Route::Playlist]);
        assert_eq!(pos, 2);
    }

    #[test]
    fn clock_position_advances_and_clamps() {
        let mut c = Clock::new(10., 8.);
        assert!(c.position() >= 8. && c.position() <= 10.);
        c.set_playing(false);
        let frozen = c.position();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(c.position(), frozen);
        c.seek(99.);
        assert_eq!(c.position(), 10.);
    }

    #[test]
    fn downloads_dedupe_is_by_video_id_shape() {
        // Placeholder for the M7 dedupe rule: two playlist rows referencing the
        // same song must produce one download. Real rule lands with the engine.
        let t = tracks();
        assert!(!t.is_empty());
    }
}
