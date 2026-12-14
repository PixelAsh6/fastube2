// fastube-group: the room state machine (M9). The HOST is the authority: every guest
// frame lands here and either produces effects (broadcasts / transport actions) or is
// rejected by permissions. No I/O - transports (LAN WS, iroh, relay) drive it from
// outside and carry the effects out.

use fastube_proto::{Frame, QueueEntry, should_reseek};

pub const MAX_MEMBERS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Host,
    Guest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// One speaker (the host, or a member who took "play here"); guests control only.
    Party,
    /// Every member plays locally; the host paces via snapshots + re-seek.
    InSync,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub may_control: bool,
    pub may_add: bool,
}

impl Member {
    pub fn guest(id: impl Into<String>, name: impl Into<String>) -> Member {
        Member {
            id: id.into(),
            name: name.into(),
            may_control: true,
            may_add: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoomState {
    pub role: Role,
    /// The id in-sync guests resolve and play locally.
    pub current_video_id: String,
    pub mode: Mode,
    pub members: Vec<Member>,
    pub playing: bool,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub title: String,
    pub artist: String,
    pub queue: Vec<QueueEntry>,
}

impl RoomState {
    /// The host-side initial room (guests start from Snapshot instead).
    pub fn host(title: impl Into<String>, artist: impl Into<String>) -> RoomState {
        RoomState {
            role: Role::Host,
            current_video_id: String::new(),
            mode: Mode::Party,
            members: Vec::new(),
            playing: false,
            position_secs: 0.0,
            duration_secs: 0.0,
            title: title.into(),
            artist: artist.into(),
            queue: Vec::new(),
        }
    }

    /// Guest-side initial room built from a host snapshot.
    pub fn guest_from(snapshot: &Frame) -> Option<RoomState> {
        if let Frame::Snapshot {
            playing,
            position_secs,
            duration_secs,
            title,
            artist,
            queue,
            ..
        } = snapshot
        {
            Some(RoomState {
                role: Role::Guest,
                current_video_id: String::new(),
                mode: Mode::InSync,
                members: Vec::new(),
                playing: *playing,
                position_secs: *position_secs,
                duration_secs: *duration_secs,
                title: title.clone(),
                artist: artist.clone(),
                queue: queue.clone(),
            })
        } else {
            None
        }
    }

    pub fn add_member(&mut self, member: Member) -> Result<(), String> {
        if self.members.len() >= MAX_MEMBERS {
            return Err(format!("room full (max {MAX_MEMBERS})"));
        }
        if self.members.iter().any(|m| m.id == member.id) {
            return Err("member already present".into());
        }
        self.members.push(member);
        Ok(())
    }

    pub fn remove_member(&mut self, id: &str) {
        self.members.retain(|m| m.id != id);
    }

    /// Handover: the named member becomes "play here" (party mode's audible output).
    /// The state machine only records the intent; transports move the audio.
    pub fn handover(&mut self, id: &str) -> Result<(), String> {
        let _ = self
            .members
            .iter()
            .find(|m| m.id == id)
            .ok_or("no such member")?;
        self.mode = Mode::Party;
        Ok(())
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
    }

    /// The host records which track is current so guests can resolve it.
    pub fn set_current_video(&mut self, video_id: impl Into<String>) {
        self.current_video_id = video_id.into();
    }

    fn member(&self, id: &str) -> Option<&Member> {
        self.members.iter().find(|m| m.id == id)
    }

    /// The host applies one guest frame. Returns the effects to run: transport actions
    /// are executed locally AND broadcast as deltas; rejections carry a reason.
    pub fn apply_guest_frame(&mut self, from: &str, frame: Frame) -> Vec<Effect> {
        let Some(member) = self.member(from) else {
            return vec![Effect::Reject(from.to_string(), "not a member")];
        };
        let may_control = member.may_control;
        let may_add = member.may_add;
        match frame {
            Frame::Play if may_control => {
                self.playing = true;
                vec![Effect::Play, Effect::Broadcast(Frame::Play)]
            }
            Frame::Pause if may_control => {
                self.playing = false;
                vec![Effect::Pause, Effect::Broadcast(Frame::Pause)]
            }
            Frame::Next | Frame::Previous if may_control => {
                vec![Effect::Broadcast(frame)]
            }
            Frame::Seek { position_secs } if may_control => {
                self.position_secs = position_secs;
                vec![Effect::SeekTo(position_secs), Effect::Broadcast(frame)]
            }
            Frame::Volume { percent } if may_control => {
                vec![Effect::Volume(percent), Effect::Broadcast(frame)]
            }
            Frame::QueueAdd {
                video_id,
                title,
                artist,
            } if may_add => {
                self.queue.push(QueueEntry {
                    video_id: video_id.clone(),
                    title: title.clone(),
                    artist: artist.clone(),
                });
                vec![Effect::Broadcast(Frame::QueueAdd {
                    video_id,
                    title,
                    artist,
                })]
            }
            Frame::JumpQueue { index } if may_control => {
                if index >= self.queue.len() {
                    vec![Effect::Reject(from.to_string(), "queue index out of range")]
                } else {
                    vec![Effect::Jump(index), Effect::Broadcast(frame)]
                }
            }
            Frame::Ping { .. } | Frame::Pong { .. } => vec![],
            Frame::Snapshot { .. } => vec![Effect::Reject(
                from.to_string(),
                "guests cannot push snapshots",
            )],
            _ => vec![Effect::Reject(from.to_string(), "not allowed")],
        }
    }

    /// The guest compares a host snapshot against local playback (in-sync mode).
    pub fn sync_decision(&self, snapshot: &Frame) -> Vec<Effect> {
        let Frame::Snapshot {
            playing,
            position_secs,
            ..
        } = snapshot
        else {
            return vec![];
        };
        let mut effects = Vec::new();
        if *playing != self.playing {
            effects.push(if *playing {
                Effect::Play
            } else {
                Effect::Pause
            });
        }
        if should_reseek(*position_secs, self.position_secs) {
            effects.push(Effect::SeekTo(*position_secs));
        }
        if self.role == Role::Host {
            return vec![]; // hosts never sync to a guest snapshot
        }
        effects
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Broadcast(Frame),
    Play,
    Pause,
    SeekTo(f64),
    Volume(i32),
    Jump(usize),
    Reject(String, &'static str),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> RoomState {
        let mut r = RoomState::host("Song", "Artist");
        r.add_member(Member::guest("g1", "Pixel phone")).unwrap();
        r.playing = false;
        r
    }

    #[test]
    fn member_cap_and_dupes() {
        let mut r = RoomState::host("a", "b");
        for i in 0..MAX_MEMBERS {
            assert!(r.add_member(Member::guest(format!("g{i}"), "n")).is_ok());
        }
        assert!(r.add_member(Member::guest("overflow", "n")).is_err());
        assert!(r.add_member(Member::guest("g0", "dupe")).is_err());
    }

    #[test]
    fn guest_control_respects_permissions() {
        let mut r = room();
        let effects = r.apply_guest_frame("g1", Frame::Play);
        assert_eq!(effects[0], Effect::Play);
        assert!(r.playing);

        let mut r = room();
        r.members[0].may_control = false;
        let effects = r.apply_guest_frame("g1", Frame::Play);
        assert!(matches!(effects[0], Effect::Reject(_, "not allowed")));
        assert!(!r.playing);
    }

    #[test]
    fn guest_add_is_permissioned_and_appends() {
        let mut r = room();
        r.members[0].may_add = false;
        let effects = r.apply_guest_frame(
            "g1",
            Frame::QueueAdd {
                video_id: "v".into(),
                title: "t".into(),
                artist: "a".into(),
            },
        );
        assert!(matches!(effects[0], Effect::Reject(_, "not allowed")));
        assert!(r.queue.is_empty());

        let mut r = room();
        r.apply_guest_frame(
            "g1",
            Frame::QueueAdd {
                video_id: "v".into(),
                title: "t".into(),
                artist: "a".into(),
            },
        );
        assert_eq!(r.queue.len(), 1);
    }

    #[test]
    fn unknown_member_rejected_and_handover_needs_member() {
        let mut r = room();
        let effects = r.apply_guest_frame("ghost", Frame::Play);
        assert!(matches!(effects[0], Effect::Reject(_, "not a member")));
        assert!(r.handover("nobody").is_err());
        assert_eq!(r.mode, Mode::Party);
        r.handover("g1").unwrap();
    }

    #[test]
    fn guest_sync_only_reseeks_beyond_threshold() {
        let snap = Frame::Snapshot {
            video_id: "v".into(),
            playing: true,
            position_secs: 10.0,
            duration_secs: 100.0,
            title: "s".into(),
            artist: "a".into(),
            queue: vec![],
            members: vec![],
        };
        let mut guest = RoomState::guest_from(&snap).unwrap();
        guest.position_secs = 10.2;
        assert!(guest.sync_decision(&snap).is_empty());
        guest.position_secs = 10.5;
        assert_eq!(guest.sync_decision(&snap), vec![Effect::SeekTo(10.0)]);
        guest.playing = false;
        let effects = guest.sync_decision(&snap);
        assert!(effects.contains(&Effect::Play));
    }

    #[test]
    fn threshold_matches_proto_constant() {
        assert_eq!(fastube_proto::RESEEK_THRESHOLD_SECS, 0.35);
    }
}
