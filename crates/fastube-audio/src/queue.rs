// Queue model: Now playing / In queue / Next up, with cross-section moves and jump-to-play.
// Pure logic, no I/O - the UI and the engine both talk to this shape.
//
// Semantics (Spotify-style): the user queue (In queue) always drains before the context
// (Next up). Jump-to-play makes the target the now-playing track; the displaced track goes to
// the front of Next up, and everything the jumped target preceded stays put.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    /// Stable identity (video id in the real app; any string here).
    pub id: String,
    pub title: String,
    pub artist: String,
}

impl Track {
    pub fn new(id: &str, title: &str, artist: &str) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    InQueue,
    NextUp,
}

#[derive(Default, Debug)]
pub struct Queue {
    pub now_playing: Option<Track>,
    pub in_queue: Vec<Track>,
    pub next_up: Vec<Track>,
}

impl Queue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_now_playing(&mut self, t: Track) {
        self.now_playing = Some(t);
    }

    pub fn add_to_queue(&mut self, t: Track) {
        self.in_queue.push(t);
    }

    pub fn add_next_up(&mut self, t: Track) {
        self.next_up.push(t);
    }

    /// Moves one item within or across the two user sections. No-op on bad indices.
    pub fn move_item(&mut self, from: (Section, usize), to: (Section, usize)) {
        let item = match from {
            (Section::InQueue, i) if i < self.in_queue.len() => self.in_queue.remove(i),
            (Section::NextUp, i) if i < self.next_up.len() => self.next_up.remove(i),
            _ => return,
        };
        // Adjust the destination index if the removal shifted the same section above it.
        let to_idx = match (from.0, to.0, to.1) {
            (s, s2, i) if s == s2 && from.1 < i => i - 1,
            _ => to.1,
        };
        match to.0 {
            Section::InQueue => {
                let i = to_idx.min(self.in_queue.len());
                self.in_queue.insert(i, item);
            }
            Section::NextUp => {
                let i = to_idx.min(self.next_up.len());
                self.next_up.insert(i, item);
            }
        }
    }

    /// Removes an item; returns it, or None on a bad index.
    pub fn remove(&mut self, section: Section, index: usize) -> Option<Track> {
        match section {
            Section::InQueue => {
                if index < self.in_queue.len() {
                    Some(self.in_queue.remove(index))
                } else {
                    None
                }
            }
            Section::NextUp => {
                if index < self.next_up.len() {
                    Some(self.next_up.remove(index))
                } else {
                    None
                }
            }
        }
    }

    /// Plays the item at (section, index) now. The displaced now-playing track (if any) goes
    /// to the front of Next up; the jumped track's section closes the gap.
    pub fn jump_to(&mut self, section: Section, index: usize) -> Option<Track> {
        let jumped = self.remove(section, index)?;
        let displaced = self.now_playing.take();
        if let Some(d) = displaced {
            self.next_up.insert(0, d);
        }
        self.now_playing = Some(jumped.clone());
        Some(jumped)
    }

    /// TrackEnded: takes the next track in play order (user queue first, then context).
    /// The finished track is gone (history lives above this model in the real app).
    pub fn advance(&mut self) -> Option<Track> {
        let next = if !self.in_queue.is_empty() {
            self.in_queue.remove(0)
        } else if !self.next_up.is_empty() {
            self.next_up.remove(0)
        } else {
            return None;
        };
        self.now_playing = Some(next.clone());
        Some(next)
    }

    /// Play order ignoring the currently playing track.
    pub fn upcoming(&self) -> impl Iterator<Item = &Track> {
        self.in_queue.iter().chain(self.next_up.iter())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: &str) -> Track {
        Track::new(id, &format!("Title {id}"), "Artist")
    }

    #[test]
    fn user_queue_drains_before_context() {
        let mut q = Queue::new();
        q.set_now_playing(t("now"));
        q.add_next_up(t("up1"));
        q.add_next_up(t("up2"));
        q.add_to_queue(t("user1"));

        assert_eq!(q.advance().unwrap().id, "user1");
        assert_eq!(q.advance().unwrap().id, "up1");
        assert_eq!(q.advance().unwrap().id, "up2");
        assert!(q.advance().is_none());
        assert_eq!(q.now_playing.unwrap().id, "up2");
    }

    #[test]
    fn move_within_and_across_sections() {
        let mut q = Queue::new();
        for id in ["a", "b", "c"] {
            q.add_next_up(t(id));
        }
        // Reorder within Next up: c to the front.
        q.move_item((Section::NextUp, 2), (Section::NextUp, 0));
        let ids: Vec<&str> = q.next_up.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["c", "a", "b"]);

        // Cross-section: a moves into the user queue.
        q.move_item((Section::NextUp, 1), (Section::InQueue, 0));
        assert_eq!(q.in_queue[0].id, "a");
        let ids: Vec<&str> = q.next_up.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["c", "b"]);

        // Down-shift index correction when moving within the same list.
        q.move_item((Section::NextUp, 0), (Section::NextUp, 2));
        let ids: Vec<&str> = q.next_up.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["b", "c"]);
    }

    #[test]
    fn jump_displaces_now_playing_to_front_of_next_up() {
        let mut q = Queue::new();
        q.set_now_playing(t("now"));
        q.add_next_up(t("u1"));
        q.add_next_up(t("u2"));

        q.jump_to(Section::NextUp, 1).unwrap();
        assert_eq!(q.now_playing.unwrap().id, "u2");
        // displaced now, then the remaining u1
        let ids: Vec<&str> = q.next_up.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["now", "u1"]);
    }

    #[test]
    fn jump_from_user_queue_keeps_context() {
        let mut q = Queue::new();
        q.set_now_playing(t("now"));
        q.add_to_queue(t("user1"));
        q.add_next_up(t("u1"));

        q.jump_to(Section::InQueue, 0).unwrap();
        assert_eq!(q.now_playing.unwrap().id, "user1");
        let ids: Vec<&str> = q.next_up.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["now", "u1"]);
    }

    #[test]
    fn bad_indices_are_noops() {
        let mut q = Queue::new();
        q.add_next_up(t("u1"));
        // Bad source index: no-op. Bad destination index: clamps to an append.
        q.move_item((Section::NextUp, 5), (Section::InQueue, 0));
        assert!(q.in_queue.is_empty());
        q.move_item((Section::NextUp, 0), (Section::InQueue, 99));
        assert_eq!(q.in_queue.len(), 1);
        assert!(q.remove(Section::NextUp, 3).is_none());
        assert!(q.jump_to(Section::NextUp, 9).is_none());
        assert_eq!(q.next_up.len(), 0);
    }

    #[test]
    fn upcoming_lists_queue_then_context() {
        let mut q = Queue::new();
        q.add_to_queue(t("user1"));
        q.add_next_up(t("u1"));
        let ids: Vec<&str> = q.upcoming().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["user1", "u1"]);
    }
}
