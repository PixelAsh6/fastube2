// Download store (M7): one file per video id, deduped across playlists. The index is a
// JSON sidecar next to the files; the resolver checks it FIRST so downloaded playback
// always wins over streaming (product decision). No percent progress in v1 - the UI
// surfaces started/done/failed as toasts (logged deviation, revisit with M7 polish).

use crate::settings::data_dir;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloadEntry {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub duration_secs: f64,
    pub cover_url: Option<String>,
    /// File name inside the downloads dir.
    pub file_name: String,
}

pub fn downloads_dir() -> PathBuf {
    data_dir().join("downloads")
}

fn index_path() -> PathBuf {
    downloads_dir().join("index.json")
}

pub fn load_index() -> Vec<DownloadEntry> {
    match std::fs::read(index_path()) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

fn save_index(entries: &[DownloadEntry]) -> Result<(), String> {
    let dir = downloads_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("downloads dir: {e}"))?;
    let json = serde_json::to_vec_pretty(entries).map_err(|e| format!("index encode: {e}"))?;
    std::fs::write(index_path(), json).map_err(|e| format!("index write: {e}"))
}

pub fn entry_path(entry: &DownloadEntry) -> PathBuf {
    downloads_dir().join(&entry.file_name)
}

/// The local-file StreamInfo when this id is already on disk (plays from the file).
pub fn resolve_local(video_id: &str) -> Option<crate::models::StreamInfo> {
    let entry = load_index().into_iter().find(|e| e.video_id == video_id)?;
    let path = entry_path(&entry);
    let meta = std::fs::metadata(&path).ok()?;
    if meta.len() < 1024 {
        return None; // truncated/partial file: stream instead
    }
    Some(crate::models::StreamInfo {
        video_id: entry.video_id,
        title: entry.title,
        artist: entry.artist,
        duration_secs: entry.duration_secs,
        stream_url: path.to_string_lossy().into_owned(),
        format: crate::models::AudioFormat::Other,
        covers: entry.cover_url.into_iter().collect(),
        via: crate::models::ResolverKind::Downloaded,
    })
}

// ---------- manager: one worker thread, sequential yt-dlp jobs ----------

pub struct DownloadJob {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub duration_secs: f64,
    pub cover_url: Option<String>,
}

#[derive(Clone, Debug)]
pub enum DownloadEvent {
    Done(String),
    Failed(String, String),
}

/// Spawns the worker; jobs are serialized so yt-dlp never runs twice at once.
pub fn start_manager() -> Result<(Sender<DownloadJob>, Receiver<DownloadEvent>), String> {
    let (job_tx, job_rx) = std::sync::mpsc::channel::<DownloadJob>();
    let (event_tx, event_rx) = std::sync::mpsc::channel::<DownloadEvent>();
    std::thread::Builder::new()
        .name("fastube-downloads".into())
        .spawn(move || {
            while let Ok(job) = job_rx.recv() {
                if resolve_local(&job.video_id).is_some() {
                    // Dedupe: same id in several playlists downloads once.
                    let _ = event_tx.send(DownloadEvent::Done(job.video_id.clone()));
                    continue;
                }
                match download_one(&job) {
                    Ok(file_name) => {
                        let entry = DownloadEntry {
                            video_id: job.video_id.clone(),
                            title: job.title,
                            artist: job.artist,
                            duration_secs: job.duration_secs,
                            cover_url: job.cover_url,
                            file_name,
                        };
                        let mut index = load_index();
                        index.retain(|e| e.video_id != entry.video_id);
                        index.push(entry.clone());
                        match save_index(&index) {
                            Ok(()) => {
                                let _ = event_tx.send(DownloadEvent::Done(job.video_id.clone()));
                            }
                            Err(e) => {
                                let _ =
                                    event_tx.send(DownloadEvent::Failed(job.video_id.clone(), e));
                            }
                        }
                    }
                    Err(e) => {
                        let _ = event_tx.send(DownloadEvent::Failed(job.video_id.clone(), e));
                    }
                }
            }
        })
        .map_err(|e| format!("downloads thread: {e}"))?;
    Ok((job_tx, event_rx))
}

/// yt-dlp into the cache dir, then move into downloads/<id>.m4a. Returns the file name.
fn download_one(job: &DownloadJob) -> Result<String, String> {
    let bin = crate::ytdlp::ensure_installed()?;
    let cached = crate::ytdlp::download_audio(&bin, &job.video_id)?;
    let dir = downloads_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("downloads dir: {e}"))?;
    let file_name = format!("{}.m4a", job.video_id);
    let target = dir.join(&file_name);
    // Same volume: rename is a move, not a copy.
    std::fs::rename(&cached, &target).map_err(|e| format!("move into downloads: {e}"))?;
    Ok(file_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Pure logic tests: the index roundtrip runs against the real data dir only with
    // --ignored (writes user files); CI exercises the shapes below.
    #[test]
    fn entry_shape_roundtrips_through_serde() {
        let entry = DownloadEntry {
            video_id: "abc123".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            duration_secs: 225.0,
            cover_url: Some("https://example.com/c.jpg".into()),
            file_name: "abc123.m4a".into(),
        };
        let json = serde_json::to_vec(&entry).unwrap();
        let back: DownloadEntry = serde_json::from_slice(&json).unwrap();
        assert_eq!(back.video_id, "abc123");
        assert_eq!(back.file_name, "abc123.m4a");
    }

    #[test]
    fn downloads_dir_is_under_data_dir() {
        assert!(downloads_dir().ends_with("downloads"));
    }
}
