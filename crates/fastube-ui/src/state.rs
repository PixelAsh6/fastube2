// Routes, navigation history, the demo playback clock, toasts and fixtures.

use std::time::Instant;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Route {
    Home,
    Explore,
    Library,
    /// The browse id (MPREbpf... / VL...) carried into the playlist page.
    Playlist(String),
    Search,
    /// Post-transfer doubtful-match review (Spotify import).
    Review,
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

// ---------- fixtures (sidebar/library placeholders until sign-in lands) ----------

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
        history_push(&mut h, &mut pos, Route::Playlist("VLtest".into()));
        assert_eq!(
            h,
            vec![
                Route::Home,
                Route::Explore,
                Route::Playlist("VLtest".to_string())
            ]
        );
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
}
