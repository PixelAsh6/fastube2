// iroh transport for group listening (M9 step 3). Host = Router accept loop keyed on
// ALPN b"fastube/group/1"; guests dial by EndpointId. Frames ride bi-directional QUIC
// streams with a u32-LE length prefix (proto::encode bytes are unframed).
//
// Same thread model as the LAN server: one dedicated tokio runtime inside one worker
// thread, std mpsc bridging to the UI. The host routes everything through the shared
// RoomState (permissions enforced identically on LAN and internet paths).

use fastube_proto::{Frame, decode, encode};
use iroh::Endpoint;
use iroh::endpoint::ReadExactError;
use iroh::endpoint::presets;
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};

pub const ALPN: &[u8] = b"fastube/group/1";

/// Mirror of RemoteHandle for the internet path.
pub struct IrohHandle {
    /// Control frames the UI must apply (transport effects already resolved).
    pub commands: Receiver<Frame>,
    /// UI -> guests: Snapshot pushes.
    pub snapshots: Sender<Frame>,
    /// The EndpointId string guests dial (the invite).
    pub invite: String,
    /// Drops the router + endpoint.
    pub shutdown: std::sync::mpsc::Sender<()>,
}

impl ProtocolHandler for HostHandler {
    async fn accept(&self, connection: iroh::endpoint::Connection) -> Result<(), AcceptError> {
        let (mut send, mut recv) = match connection.accept_bi().await {
            Ok(pair) => pair,
            Err(_) => {
                return Err(AcceptError::from_err(std::io::Error::other("no bi stream")));
            }
        };
        let member_id = match read_frame(&mut recv).await {
            Ok(Some(Frame::Join { id, name })) => {
                let mut room = self.room.lock().expect("room lock");
                if room
                    .add_member(fastube_group::Member::guest(id.clone(), name))
                    .is_err()
                {
                    return Err(AcceptError::from_err(std::io::Error::other(
                        "room full or duplicate",
                    )));
                }
                let snapshot = room_snapshot(&room);
                drop(room);
                let _ = self.broadcast.send(snapshot);
                id
            }
            _ => {
                return Err(AcceptError::from_err(std::io::Error::other(
                    "first frame must be Join",
                )));
            }
        };
        let mut bcast = self.broadcast.subscribe();
        loop {
            tokio::select! {
                // Guest control frames.
                frame = read_frame(&mut recv) => {
                    match frame {
                        Ok(Some(frame)) => {
                            for effect in apply(&self.room, &member_id, frame) {
                                match effect {
                                    fastube_group::Effect::Broadcast(f) => {
                                        let _ = self.broadcast.send(f);
                                    }
                                    fastube_group::Effect::Play => {
                                        let _ = self.commands.send(Frame::Play);
                                    }
                                    fastube_group::Effect::Pause => {
                                        let _ = self.commands.send(Frame::Pause);
                                    }
                                    fastube_group::Effect::SeekTo(s) => {
                                        let _ = self
                                            .commands
                                            .send(Frame::Seek { position_secs: s });
                                    }
                                    fastube_group::Effect::Volume(v) => {
                                        let _ = self
                                            .commands
                                            .send(Frame::Volume { percent: v });
                                    }
                                    fastube_group::Effect::Jump(i) => {
                                        let _ = self.commands.send(Frame::JumpQueue { index: i });
                                    }
                                    fastube_group::Effect::Reject(_, reason) => {
                                        eprintln!("iroh reject: {reason}");
                                    }
                                }
                            }
                        }
                        Ok(None) | Err(_) => break,
                    }
                }
                // Host snapshots back to this guest.
                snap = bcast.recv() => {
                    match snap {
                        Ok(frame) => {
                            if write_frame(&mut send, &frame).await.is_err() {
                                break;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    }
                }
            }
        }
        self.room
            .lock()
            .expect("room lock")
            .remove_member(&member_id);
        let room = self.room.lock().expect("room lock");
        let _ = self.broadcast.send(room_snapshot(&room));
        Ok(())
    }
}

#[derive(Debug)]
struct HostHandler {
    commands: Sender<Frame>,
    broadcast: tokio::sync::broadcast::Sender<Frame>,
    room: Arc<std::sync::Mutex<fastube_group::RoomState>>,
}

fn apply(
    room: &Arc<std::sync::Mutex<fastube_group::RoomState>>,
    member_id: &str,
    frame: Frame,
) -> Vec<fastube_group::Effect> {
    room.lock()
        .expect("room lock")
        .apply_guest_frame(member_id, frame)
}

fn room_snapshot(room: &fastube_group::RoomState) -> Frame {
    Frame::Snapshot {
        video_id: room.current_video_id.clone(),
        playing: room.playing,
        position_secs: room.position_secs,
        duration_secs: room.duration_secs,
        title: room.title.clone(),
        artist: room.artist.clone(),
        queue: room.queue.clone(),
        members: room.members.iter().map(|m| m.name.clone()).collect(),
    }
}

// ---------- framing: u32-LE length prefix + encoded frame ----------

async fn write_frame(send: &mut iroh::endpoint::SendStream, frame: &Frame) -> Result<(), String> {
    let bytes = encode(frame).map_err(|e| format!("{e:?}"))?;
    let mut buf = Vec::with_capacity(4 + bytes.len());
    buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(&bytes);
    send.write_all(&buf)
        .await
        .map_err(|e| format!("frame write: {e}"))
}

async fn read_frame(recv: &mut iroh::endpoint::RecvStream) -> Result<Option<Frame>, String> {
    let mut len_buf = [0u8; 4];
    match recv.read_exact(&mut len_buf).await {
        Ok(()) => {}
        Err(ReadExactError::FinishedEarly(_)) => return Ok(None),
        Err(e) => return Err(format!("len read: {e}")),
    }
    let len = u32::from_le_bytes(len_buf) as usize;
    if len > fastube_proto::MAX_FRAME_BYTES {
        return Err("frame too large".into());
    }
    let mut buf = vec![0u8; len];
    recv.read_exact(&mut buf)
        .await
        .map_err(|e| format!("frame read: {e}"))?;
    decode(&buf).map(Some).map_err(|e| format!("{e:?}"))
}

/// Boots the host: endpoint + router on a dedicated runtime thread. The invite
/// (EndpointId string) comes back once the endpoint is bound.
pub fn start_host(
    room: Arc<std::sync::Mutex<fastube_group::RoomState>>,
) -> Result<IrohHandle, String> {
    use std::sync::mpsc::RecvTimeoutError;
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Frame>();
    let (snap_tx, snap_rx) = std::sync::mpsc::channel::<Frame>();
    let (broadcast, _) = tokio::sync::broadcast::channel::<Frame>(16);
    let (shutdown_tx, shutdown_rx) = std::sync::mpsc::channel::<()>();
    let (invite_tx, invite_rx) = std::sync::mpsc::channel::<String>();
    let broadcast_handle = broadcast.clone();

    std::thread::Builder::new()
        .name("fastube-iroh".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .expect("iroh tokio runtime");
            rt.block_on(async move {
                let endpoint = match Endpoint::bind(presets::N0).await {
                    Ok(ep) => ep,
                    Err(e) => {
                        eprintln!("iroh bind failed: {e}");
                        return;
                    }
                };
                let _ = invite_tx.send(endpoint.id().to_string());
                let handler = HostHandler {
                    commands: cmd_tx,
                    broadcast: broadcast.clone(),
                    room: room.clone(),
                };
                let router = Router::builder(endpoint).accept(ALPN, handler).spawn();
                // Snapshot pump: UI channel -> broadcast -> per-guest streams, with a
                // poll for the shutdown signal.
                loop {
                    match snap_rx.recv_timeout(std::time::Duration::from_millis(200)) {
                        Ok(frame) => {
                            // Keep the room's current track id in step so guests can
                            // resolve the playing track.
                            room.lock()
                                .expect("room lock")
                                .set_current_video(match &frame {
                                    Frame::Snapshot { video_id, .. } => video_id.as_str(),
                                    _ => "",
                                });
                            pump_tx_send(&broadcast_handle, frame);
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => {
                            if shutdown_rx.try_recv().is_ok() {
                                break;
                            }
                        }
                    }
                }
                drop(router);
            });
        })
        .map_err(|e| format!("iroh thread: {e}"))?;

    let invite = invite_rx
        .recv_timeout(std::time::Duration::from_secs(20))
        .map_err(|_| "iroh endpoint bind timed out".to_string())?;
    Ok(IrohHandle {
        commands: cmd_rx,
        snapshots: snap_tx,
        invite,
        shutdown: shutdown_tx,
    })
}

fn pump_tx_send(tx: &tokio::sync::broadcast::Sender<Frame>, frame: Frame) {
    let _ = tx.send(frame);
}

// ---------- guest side ----------

/// What a joining FasTUBE instance gets: host snapshots/effects in, control frames out.
pub struct GuestHandle {
    pub incoming: Receiver<Frame>,
    pub send: Sender<Frame>,
    pub shutdown: std::sync::mpsc::Sender<()>,
}

/// Dials a host by its EndpointId invite string and announces us with a Join frame.
pub fn join_host(invite: &str, my_name: &str) -> Result<GuestHandle, String> {
    let invite = invite.trim().to_string();
    let my_name = my_name.to_string();
    let (in_tx, in_rx) = std::sync::mpsc::channel::<Frame>();
    let (send_tx, send_rx) = std::sync::mpsc::channel::<Frame>();
    let (shutdown_tx, shutdown_rx) = std::sync::mpsc::channel::<()>();

    std::thread::Builder::new()
        .name("fastube-iroh-guest".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .expect("guest tokio runtime");
            rt.block_on(async move {
                let endpoint = match Endpoint::bind(presets::N0).await {
                    Ok(ep) => ep,
                    Err(e) => {
                        let _ = in_tx.send(Frame::Ping {
                            nonce: u64::MAX,
                            t1: 0.0,
                        });
                        eprintln!("guest iroh bind failed: {e}");
                        return;
                    }
                };
                // EndpointId is a z32/base32 string; parse errors end the join.
                let Ok(host_id) = invite.parse::<iroh::EndpointId>() else {
                    eprintln!("invalid invite id");
                    return;
                };
                let conn = match endpoint.connect(host_id, ALPN).await {
                    Ok(c) => c,
                    Err(e) => {
                        eprintln!("guest dial failed: {e}");
                        return;
                    }
                };
                let (mut send, mut recv) = match conn.accept_bi().await {
                    Ok(pair) => pair,
                    Err(e) => {
                        eprintln!("guest bi open failed: {e}");
                        return;
                    }
                };
                // Join first (the host requires it as the first frame).
                let me = format!("g-{:x}", std::process::id());
                let join = Frame::Join {
                    id: me,
                    name: my_name.to_string(),
                };
                if write_frame(&mut send, &join).await.is_err() {
                    return;
                }
                loop {
                    tokio::select! {
                        frame = read_frame(&mut recv) => {
                            match frame {
                                Ok(Some(f)) => {
                                    let _ = in_tx.send(f);
                                }
                                Ok(None) => break,
                                Err(e) => {
                                    eprintln!("guest read: {e}");
                                    break;
                                }
                            }
                        }
                        _ = tokio::time::sleep(std::time::Duration::from_millis(150)) => {
                            // Poll local send/shutdown between host frames.
                            loop {
                                match send_rx.try_recv() {
                                    Ok(f) => {
                                        if write_frame(&mut send, &f).await.is_err() {
                                            return;
                                        }
                                    }
                                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                                    Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
                                }
                            }
                            if shutdown_rx.try_recv().is_ok() {
                                return;
                            }
                        }
                    }
                }
            });
        })
        .map_err(|e| format!("guest thread: {e}"))?;

    Ok(GuestHandle {
        incoming: in_rx,
        send: send_tx,
        shutdown: shutdown_tx,
    })
}
