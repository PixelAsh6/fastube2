// fastube-remote: LAN control server (M8). Own tokio runtime inside one thread; the UI
// talks to it over std mpsc (same bridge pattern as every other worker). Guests must
// carry the pairing token BEFORE any frame is decoded - it is checked at the WS upgrade.

use axum::Router;
pub mod iroh_tx;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use fastube_proto::{Frame, decode, encode};

use futures_util::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

/// What the app gets back after starting the server.
pub struct RemoteHandle {
    /// Control frames from phones (UI drains each render).
    pub commands: Receiver<Frame>,
    /// UI -> phones: send Snapshot frames (queued to the broadcast pump).
    pub snapshots: Sender<Frame>,
    /// http://<lan-ip>:<port>/ (join URL; token appended via #).
    pub url: String,
    pub token: String,
    pub port: u16,
}

struct AppState {
    token: String,
    commands: Mutex<Sender<Frame>>,
    broadcast: tokio::sync::broadcast::Sender<Frame>,
    /// Host-authoritative room: permissions enforced server-side so the UI only
    /// ever sees effects it should act on.
    room: Arc<std::sync::Mutex<fastube_group::RoomState>>,
}

/// Starts the server thread. Fails when the port bind does (firewall etc.).
pub fn start() -> Result<RemoteHandle, String> {
    use std::time::{SystemTime, UNIX_EPOCH};

    let token = format!(
        "{:016x}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0)
            ^ (std::process::id() as u64).wrapping_mul(0x9E3779B97F4A7C15)
    );
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Frame>();
    let (snap_tx, snap_rx) = std::sync::mpsc::channel::<Frame>();
    let (broadcast, _) = tokio::sync::broadcast::channel::<Frame>(16);
    let room = Arc::new(std::sync::Mutex::new(fastube_group::RoomState::host(
        "Nothing playing",
        "",
    )));
    let state = Arc::new(AppState {
        token: token.clone(),
        commands: Mutex::new(cmd_tx),
        broadcast: broadcast.clone(),
        room: room.clone(),
    });

    // Bind first so the URL is known before returning.
    let listener =
        std::net::TcpListener::bind(("0.0.0.0", 0)).map_err(|e| format!("remote bind: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("addr: {e}"))?
        .port();
    let lan_ip = local_lan_ip().unwrap_or_else(|| "127.0.0.1".into());
    let url = format!("http://{lan_ip}:{port}/");

    let state_for_run = state.clone();
    std::thread::Builder::new()
        .name("fastube-remote".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .expect("remote tokio runtime");
            rt.block_on(async move {
                let app = Router::new()
                    .route("/", get(remote_page))
                    .route("/qr.svg", get(qr_svg))
                    .route("/ws", get(ws_upgrade))
                    .with_state(state_for_run);
                let tokio_listener =
                    tokio::net::TcpListener::from_std(listener).expect("tokio listener");
                axum::serve(tokio_listener, app)
                    .await
                    .expect("remote serve");
            });
        })
        .map_err(|e| format!("remote thread: {e}"))?;

    // Snapshot pump: std mpsc (UI thread) -> tokio broadcast (ws tasks). send() is sync.
    let broadcast_pump = broadcast.clone();
    std::thread::Builder::new()
        .name("fastube-remote-pump".into())
        .spawn(move || {
            while let Ok(frame) = snap_rx.recv() {
                // Keep the room's current track id in step with what the host plays
                // so in-sync guests can resolve it.
                if let Frame::Snapshot { ref video_id, .. } = frame {
                    state_room_current(&room, video_id);
                }
                let _ = broadcast_pump.send(frame);
            }
        })
        .map_err(|e| format!("pump thread: {e}"))?;

    // Advertise on the LAN so phones can discover without typing the URL. Failure is
    // non-fatal: the QR/link still works.
    let mdns_name = format!("fastube-{port}");
    if let Ok(mdns) = mdns_sd::ServiceDaemon::new()
        && let Ok(service) = mdns_sd::ServiceInfo::new(
            "_fastube-remote._tcp.local.",
            &mdns_name,
            &format!("{mdns_name}.local."),
            &lan_ip,
            port,
            None,
        )
        .map(|info| info.enable_addr_auto())
    {
        let _ = mdns.register(service);
    }

    Ok(RemoteHandle {
        commands: cmd_rx,
        snapshots: snap_tx,
        url,
        token,
        port,
    })
}

fn state_room_current(room: &Arc<std::sync::Mutex<fastube_group::RoomState>>, id: &str) {
    room.lock().expect("room lock").set_current_video(id);
}

fn local_lan_ip() -> Option<String> {
    // Connect a UDP socket to a public address (no packets sent) to learn the LAN iface.
    let sock = std::net::UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    sock.local_addr().ok().map(|a| a.ip().to_string())
}

async fn remote_page() -> Html<&'static str> {
    Html(REMOTE_PAGE)
}

async fn qr_svg(State(state): State<Arc<AppState>>) -> Response {
    let url = format!("{}#{}", public_url_hint(), state.token);
    match fast_qr::QRBuilder::new(url).build() {
        Ok(qr) => (
            [(axum::http::header::CONTENT_TYPE, "image/svg+xml")],
            qr.to_str(),
        )
            .into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn public_url_hint() -> String {
    // The QR is rendered by the host's own browser request context; embed the LAN URL
    // prefix the server computed (fragment carries only the token).
    format!(
        "http://{}",
        local_lan_ip().unwrap_or_else(|| "127.0.0.1".into())
    )
}

async fn ws_upgrade(
    Query(q): Query<HashMap<String, String>>,
    State(state): State<Arc<AppState>>,
    ws: WebSocketUpgrade,
) -> Response {
    if q.get("token").map(String::as_str) != Some(state.token.as_str()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    ws.on_upgrade(move |socket| ws_loop(socket, state))
}

/// Join registers the member; guest frames go through the room state machine. Returns
/// the effects the transport layer must run.
fn route_frame(
    state: &AppState,
    member_id: &mut Option<String>,
    frame: Frame,
) -> Vec<fastube_group::Effect> {
    match frame {
        Frame::Join { id, name } => {
            let mut room = state.room.lock().expect("room lock");
            let outcome = room.add_member(fastube_group::Member::guest(id.clone(), name));
            match outcome {
                Ok(()) => {
                    *member_id = Some(id);
                    vec![fastube_group::Effect::Broadcast(broadcast_room_snapshot(
                        &room,
                    ))]
                }
                Err(e) => {
                    eprintln!("remote join rejected: {e}");
                    vec![]
                }
            }
        }
        frame if member_id.is_some() => {
            let mut room = state.room.lock().expect("room lock");
            room.apply_guest_frame(member_id.as_deref().unwrap_or(""), frame)
        }
        // Control before joining is dropped (the page always joins first).
        _ => vec![],
    }
}

/// The host's own view of the room, for guests.
fn broadcast_room_snapshot(room: &fastube_group::RoomState) -> Frame {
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

async fn ws_loop(socket: WebSocket, state: Arc<AppState>) {
    let (mut sink, mut stream) = socket.split();
    let mut bcast = state.broadcast.subscribe();
    // Which member id this connection claimed via Join (None = not joined yet).
    let mut member_id: Option<String> = None;
    loop {
        tokio::select! {
            // Phone -> PC control frames.
            msg = stream.next() => {
                match msg {
                    Some(Ok(Message::Binary(bytes))) => {
                        match decode(&bytes) {
                            Ok(frame) => {
                                // Liveness probe: echo Pings straight back as Pongs so
                                // the page can show a latency number.
                                if let Frame::Ping { nonce, t1 } = frame {
                                    let _ = state.broadcast.send(Frame::Pong { nonce, t1, t2: 0.0 });
                                    continue;
                                }
                                for effect in route_frame(&state, &mut member_id, frame) {
                                    match effect {
                                        fastube_group::Effect::Broadcast(f) => {
                                            let _ = state.broadcast.send(f);
                                        }
                                        fastube_group::Effect::Reject(_, reason) => {
                                            eprintln!("remote reject: {reason}");
                                        }
                                        other => {
                                            // Transport effects ride the same channel
                                            // the UI already drains.
                                            let frame = match other {
                                                fastube_group::Effect::Play => Frame::Play,
                                                fastube_group::Effect::Pause => Frame::Pause,
                                                fastube_group::Effect::SeekTo(s) => Frame::Seek { position_secs: s },
                                                fastube_group::Effect::Volume(v) => Frame::Volume { percent: v },
                                                fastube_group::Effect::Jump(i) => Frame::JumpQueue { index: i },
                                                _ => continue,
                                            };
                                            let _ = state
                                                .commands
                                                .lock()
                                                .expect("commands lock")
                                                .send(frame);
                                        }
                                    }
                                }
                            }
                            // Oversized/malformed frames drop the connection.
                            Err(_) => break,
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {} // text/ping frames ignored
                    Some(Err(_)) => break,
                }
            }
            // PC -> phone snapshots.
            frame = bcast.recv() => {
                match frame {
                    Ok(frame) => {
                        if let Ok(bytes) = encode(&frame)
                            && sink.send(Message::Binary(bytes.into())).await.is_err()
                        {
                            break;
                        }
                    }
                    // All senders dropped = server shutting down.
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                }
            }
        }
    }
    // Disconnect: drop the member from the room and tell everyone.
    if let Some(id) = member_id {
        state.room.lock().expect("room lock").remove_member(&id);
        let room = state.room.lock().expect("room lock");
        let _ = state.broadcast.send(broadcast_room_snapshot(&room));
    }
}

/// The embedded remote page: control-only v1 (audio-to-phone PCM is the M8 stretch).
const REMOTE_PAGE: &str = r#"<!doctype html>
<html><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>FasTUBE remote</title>
<style>
:root{--bg:#0C0A0E;--s:#16131A;--r:#211C26;--t:#F4F1F6;--m:#B9B2BF;--a:#A24DFF}
body{margin:0;background:var(--bg);color:var(--t);font:16px system-ui;padding:16px}
#now{font-weight:700;font-size:18px;margin-bottom:4px}
#artist{color:var(--m);font-size:14px;margin-bottom:16px}
.row{display:flex;gap:8px;align-items:center;margin-bottom:12px}
button{flex:1;padding:14px;border:0;border-radius:12px;background:var(--r);color:var(--t);font-size:18px}
button.wide{flex:2;background:var(--a);font-weight:700}
input[type=range]{flex:1}
#q{margin-top:12px;font-size:14px;color:var(--m)}
#q div{padding:8px;border-bottom:1px solid #2C2632}
</style></head><body>
<div id="now">Not connected</div><div id="artist">open this page from the QR</div>
<div class="row"><button id="prev">&#9198;</button><button id="pp" class="wide">&#9654;</button><button id="next">&#9197;</button></div>
<div class="row"><span>Seek</span><input id="seek" type="range" min="0" max="1000" value="0"></div>
<div class="row"><span>Vol</span><input id="vol" type="range" min="0" max="100" value="50"></div>
<div id="q"></div>
<script>
const token = location.hash.slice(1);
const myId = Math.random().toString(36).slice(2, 10);
const myName = "Phone";
const ws = new WebSocket(`ws://${location.host}/ws?token=${token}`);
let playing = false, pos = 0, dur = 1, seeking = false;
const $ = id => document.getElementById(id);
const send = f => ws.readyState === 1 && ws.send(JSON.stringify(f));
ws.onopen = () => {
    send({t:"Join", v:{id: myId, name: myName}});
    pingSent = performance.now(); send({t:"Ping", v:{nonce:1, t1:0}});
    setInterval(() => { pingSent = performance.now(); send({t:"Ping", v:{nonce:1, t1:0}}); }, 2000);
  };
ws.onmessage = ev => {
  const f = JSON.parse(ev.data); const v = f.v ?? {};
  if (f.t === "Snapshot") {
    playing = v.playing; pos = v.position_secs; dur = v.duration_secs || 1;
    $("now").textContent = v.title || "Nothing playing";
    $("artist").textContent = v.artist || "";
    $("status").textContent = `rtt ${rtt.toFixed(1)} ms - snapshots every 2s`;
    $("pp").innerHTML = playing ? "&#10074;&#10074;" : "&#9654;";
    if (!seeking) $("seek").value = Math.round(pos / dur * 1000);
    $("q").innerHTML = (v.queue || []).map(e => `<div>${e.title} - ${e.artist}</div>`).join("");
    document.title = `(${(v.members || []).length}) FasTUBE remote`;
  }
};
ws.onclose = () => { $("now").textContent = "Disconnected"; };
$("pp").onclick = () => send({t: playing ? "Pause" : "Play"});
$("prev").onclick = () => send({t:"Previous"});
$("next").onclick = () => send({t:"Next"});
$("seek").oninput = () => { seeking = true; };
$("seek").onchange = () => { seeking = false; send({t:"Seek", v:{position_secs: $("seek").value / 1000 * dur}}); };
$("vol").oninput = () => send({t:"Volume", v:{percent: +$("vol").value}});
</script></body></html>
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_mentions_ws_and_token_gate() {
        assert!(REMOTE_PAGE.contains("/ws?token="));
        assert!(REMOTE_PAGE.contains("Snapshot"));
    }
}
