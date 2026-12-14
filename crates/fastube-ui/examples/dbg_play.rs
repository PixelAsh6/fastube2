// Debug chain: resolve a videoId exactly like the UI does, then open + play it through
// the audio engine. Prints which resolver path ran and whether playback advances.
use std::time::Duration;

fn main() {
    let id = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "O7_hvm34Obo".into());
    let resolver = match fastube_core::Resolver::start() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("resolver start failed: {e}");
            return;
        }
    };
    let t0 = std::time::Instant::now();
    let info = match resolver.resolve(&id) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("resolve failed after {:?}: {e}", t0.elapsed());
            return;
        }
    };
    eprintln!(
        "resolved in {:?}: {} - {} ({:.0}s) via {:?}",
        t0.elapsed(),
        info.artist,
        info.title,
        info.duration_secs,
        info.via
    );
    eprintln!("stream_url = {}", info.stream_url);

    let (eng, _rx) = match fastube_audio::AudioEngine::new() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("engine init failed: {e}");
            return;
        }
    };
    if let Err(e) = eng.open_file(std::path::Path::new(&info.stream_url)) {
        eprintln!("open_file failed: {e}");
        return;
    }
    eng.play();
    for _ in 0..6 {
        std::thread::sleep(Duration::from_millis(500));
        eprintln!("pos={:.2} playing={}", eng.position_secs(), eng.playing());
    }
}
