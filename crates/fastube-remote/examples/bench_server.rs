// Headless transport benchmark: starts the LAN remote server with synthetic snapshots
// (no GPUI, no audio). Open the printed URL in a browser; the page shows RTT and
// snapshot cadence. Measure host-side CPU with typeperf while the page is connected.

use fastube_proto::{Frame, QueueEntry};

fn main() {
    let handle = fastube_remote::start().expect("remote server");
    println!("url={}", handle.url);
    println!("token={}", handle.token);
    println!("open the url#token in a browser; ctrl+c quits");

    let snapshots = handle.snapshots;
    let ticker = std::thread::Builder::new()
        .name("bench-snapshots".into())
        .spawn(move || {
            let queue = vec![QueueEntry {
                video_id: String::new(),
                title: "Bench track one".into(),
                artist: "Artist A".into(),
            }];
            loop {
                let _ = snapshots.send(Frame::Snapshot {
                    video_id: String::new(),
                    playing: true,
                    position_secs: 42.0,
                    duration_secs: 200.0,
                    title: "Bench track".into(),
                    artist: "Artist A".into(),
                    queue: queue.clone(),
                    members: vec!["bench host".into()],
                });
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
        })
        .expect("ticker");

    let _ = ticker;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}
