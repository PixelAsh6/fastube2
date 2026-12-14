// The M3 resolver: video id -> StreamInfo{local_path}. Chosen chain:
// cache (30 min) -> HLS manifest (cookie-less, NO PO token needed) -> yt-dlp fallback after
// two EJS/InnerTube failures in this session. HTTPS opus 251 needs a PO token (research
// 2026-12-13) and is deliberately out of scope until we ship a token provider.

use crate::ejs::{Challenges, Solver};
use crate::http;
use crate::innertube;
use crate::models::{AudioFormat, ResolverKind, StreamInfo};
use crate::ytcfg;

const CACHE_TTL_SECS: u64 = 30 * 60;

pub struct Resolver {
    solver: Solver,
    ejs_failures: std::sync::atomic::AtomicU32,
    cache: std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, StreamInfo)>>,
}

impl Resolver {
    pub fn start() -> Result<Self, String> {
        Ok(Self {
            solver: Solver::start()?,
            ejs_failures: std::sync::atomic::AtomicU32::new(0),
            cache: std::sync::Mutex::new(std::collections::HashMap::new()),
        })
    }

    /// Blocking; run on a worker thread. Returns a StreamInfo whose stream_url points at a
    /// local file (download store first, then the HLS-built .aac cache).
    pub fn resolve(&self, video_id: &str) -> Result<StreamInfo, String> {
        // Downloaded playback wins over streaming (M7 product rule).
        if let Some(local) = crate::downloads::resolve_local(video_id) {
            return Ok(local);
        }
        if let Some((at, info)) = self.cache.lock().expect("resolver cache").get(video_id)
            && at.elapsed().as_secs() < CACHE_TTL_SECS
        {
            return Ok(info.clone());
        }

        let result = self.resolve_uncached(video_id);
        match result {
            Ok(info) => {
                self.cache.lock().expect("resolver cache").insert(
                    video_id.to_string(),
                    (std::time::Instant::now(), info.clone()),
                );
                Ok(info)
            }
            Err(e) => Err(e),
        }
    }

    fn resolve_uncached(&self, video_id: &str) -> Result<StreamInfo, String> {
        let fallback_due = self.ejs_failures.load(std::sync::atomic::Ordering::Relaxed) >= 2;
        if fallback_due {
            eprintln!("resolver: fallback trip active, using yt-dlp for {video_id}");
            return self.via_ytdlp(video_id);
        }

        match self.via_hls(video_id) {
            Ok(info) => Ok(info),
            Err(e) => {
                eprintln!("resolver: HLS path failed for {video_id}: {e}");
                let fails = self
                    .ejs_failures
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                    + 1;
                eprintln!("resolver: EJS-family failure {fails}/2");
                self.via_ytdlp(video_id)
            }
        }
    }

    fn via_hls(&self, video_id: &str) -> Result<StreamInfo, String> {
        let player = innertube::player(video_id)?;
        let title = player
            .pointer("/videoDetails/title")
            .and_then(|t| t.as_str())
            .unwrap_or("Unknown title")
            .to_string();
        let artist = player
            .pointer("/videoDetails/author")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string();
        let duration_secs = player
            .pointer("/videoDetails/lengthSeconds")
            .and_then(|s| s.as_str())
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0);
        let covers = crate::images::cover_candidates(video_id, &player);

        // Direct audio first: the visionOS client hands out un-ciphered itag URLs, so a
        // plain file download (seconds) works with no manifest and no yt-dlp. itag 140 is
        // 128k AAC in an m4a container, which the engine already decodes for local files.
        let direct = player
            .pointer("/streamingData/adaptiveFormats")
            .and_then(|f| f.as_array())
            .and_then(|fmts| {
                fmts.iter()
                    .find(|f| f.get("itag").and_then(|i| i.as_i64()) == Some(140))
                    .or_else(|| {
                        fmts.iter()
                            .find(|f| f.get("itag").and_then(|i| i.as_i64()) == Some(139))
                    })
                    .and_then(|f| f.get("url").and_then(|u| u.as_str()).map(String::from))
            });
        if let Some(url) = direct {
            let path = crate::hls::download_direct(&url, video_id, "m4a")?;
            return Ok(StreamInfo {
                video_id: video_id.to_string(),
                title,
                artist,
                duration_secs,
                stream_url: path.to_string_lossy().into_owned(),
                format: AudioFormat::Other,
                covers,
                via: ResolverKind::Innertube,
            });
        }

        let Some(manifest_url) = player
            .get("hlsManifestUrl")
            .and_then(|m| m.as_str())
            .map(|s| s.to_string())
        else {
            return Err("player response has no direct audio and no HLS manifest".into());
        };

        let path = crate::hls::build_aac(&manifest_url, video_id, duration_secs)?;

        Ok(StreamInfo {
            video_id: video_id.to_string(),
            title,
            artist,
            duration_secs,
            // Local file: the audio engine plays it like any other track.
            stream_url: path.to_string_lossy().into_owned(),
            format: AudioFormat::Other,
            covers,
            via: ResolverKind::Innertube,
        })
    }

    /// Deciphered URL path: fetches the player JS, runs EJS, rebuilds an HTTPS url and
    /// probes it. Kept for the future PO-token era; unused while HLS is the primary path.
    #[allow(dead_code)]
    fn solve_sig_n(
        &self,
        player_js: &str,
        challenges: &Challenges,
    ) -> Result<crate::ejs::Solved, String> {
        self.solver.solve(player_js, challenges)
    }

    fn via_ytdlp(&self, video_id: &str) -> Result<StreamInfo, String> {
        let bin = crate::ytdlp::ensure_installed()?;
        let json = crate::ytdlp::extract(&bin, video_id)?;
        let title = json
            .get("title")
            .and_then(|t| t.as_str())
            .unwrap_or("Unknown title")
            .to_string();
        let artist = json
            .get("uploader")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string();
        let duration_secs = json.get("duration").and_then(|d| d.as_f64()).unwrap_or(0.0);
        // Ask yt-dlp for a pre-muxed/ADTS-friendly audio file we can play directly.
        let local = crate::ytdlp::download_audio(&bin, video_id)?;
        let covers = crate::images::cover_candidates(video_id, &serde_json::Value::Null);
        Ok(StreamInfo {
            video_id: video_id.to_string(),
            title,
            artist,
            duration_secs,
            stream_url: local.to_string_lossy().into_owned(),
            format: AudioFormat::Other,
            covers,
            via: ResolverKind::YtDlp,
        })
    }
}

/// Player JS source with the ytcfg URL; used by tests and the future HTTPS path.
#[allow(dead_code)]
pub fn player_source() -> Result<String, String> {
    let cfg = ytcfg::get();
    if cfg.player_js.is_empty() {
        return Err("no player JS url".into());
    }
    http::get_text(&cfg.player_js).ok_or_else(|| "player js fetch failed".into())
}
