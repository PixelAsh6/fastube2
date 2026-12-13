// yt-dlp.exe run-time fallback: download (SHA2-256SUMS verified), cache in data_dir/bin,
// run with our run-time-downloaded QuickJS qjs.exe, parse JSON, download bestaudio to an
// m4a we can play. Both executables are run-time downloads and never bundled (licensing).

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crate::http;
use crate::settings::data_dir;

const YTDLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
const SUMS_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS";
const QJS_URL: &str =
    "https://github.com/quickjs-ng/quickjs/releases/latest/download/qjs-windows-x86_64.exe";
const REFRESH_DAYS: u64 = 7;

fn bin_dir() -> PathBuf {
    data_dir().join("bin")
}

/// Returns the yt-dlp.exe path, downloading (with hash verify) when missing or stale.
pub fn ensure_installed() -> Result<PathBuf, String> {
    std::fs::create_dir_all(bin_dir()).map_err(|e| format!("bin dir: {e}"))?;
    let exe = bin_dir().join("yt-dlp.exe");
    let stale = std::fs::metadata(&exe)
        .ok()
        .and_then(|m| m.modified().ok())
        .map(|t| {
            t.elapsed()
                .map(|e| e > Duration::from_secs(REFRESH_DAYS * 86400))
                .unwrap_or(true)
        })
        .unwrap_or(true);
    if !stale {
        return Ok(exe);
    }
    eprintln!("resolver: downloading yt-dlp.exe");
    let body = http::get_bytes(YTDLP_URL).ok_or("yt-dlp.exe download failed")?;
    verify_sha256(&body, "yt-dlp.exe")?;
    std::fs::write(&exe, &body).map_err(|e| format!("write yt-dlp: {e}"))?;
    ensure_qjs()?;
    Ok(exe)
}

fn ensure_qjs() -> Result<PathBuf, String> {
    let exe = bin_dir().join("qjs.exe");
    if exe.exists() {
        return Ok(exe);
    }
    eprintln!("resolver: downloading qjs.exe");
    let body = http::get_bytes(QJS_URL).ok_or("qjs.exe download failed")?;
    std::fs::write(&exe, &body).map_err(|e| format!("write qjs: {e}"))?;
    Ok(exe)
}

/// Grep-style verification against the published SHA2-256SUMS file (name-prefixed line).
fn verify_sha256(body: &[u8], asset_name: &str) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let hash = {
        let mut hasher = Sha256::new();
        hasher.update(body);
        format!("{:x}", hasher.finalize())
    };
    let Some(sums) = http::get_text(SUMS_URL) else {
        // SUMS fetch failed: fail closed per the security gate.
        return Err("SHA2-256SUMS fetch failed; refusing to install".into());
    };
    for line in sums.lines() {
        let mut parts = line.split_whitespace();
        let Some(expected) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next() else { continue };
        if name == format!("*{asset_name}") || name == asset_name {
            if expected.eq_ignore_ascii_case(&hash) {
                return Ok(());
            }
            return Err(format!(
                "sha256 mismatch for {asset_name}: expected {expected}, got {hash}"
            ));
        }
    }
    Err(format!("{asset_name} not listed in SHA2-256SUMS"))
}

/// `-J` metadata extraction (no download): returns the info JSON.
pub fn extract(bin: &PathBuf, video_id: &str) -> Result<serde_json::Value, String> {
    let url = format!("https://www.youtube.com/watch?v={video_id}");
    let out = run(bin, &["-J", "--no-warnings", url.as_str()])?;
    serde_json::from_str(&out).map_err(|e| format!("yt-dlp json: {e}"))
}

/// Downloads bestaudio into data_dir/cache/<id>.m4a, returns the path.
pub fn download_audio(bin: &PathBuf, video_id: &str) -> Result<PathBuf, String> {
    let out_dir = data_dir().join("cache");
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("cache dir: {e}"))?;
    let out_template = out_dir.join(format!("{video_id}.%(ext)s"));
    let url = format!("https://www.youtube.com/watch?v={video_id}");
    run(
        bin,
        &[
            "--no-warnings",
            "-f",
            "140/251/bestaudio",
            "-o",
            out_template.to_str().ok_or("cache path utf8")?,
            url.as_str(),
        ],
    )?;
    let path = out_dir.join(format!("{video_id}.m4a"));
    if path.exists() {
        Ok(path)
    } else {
        Err("yt-dlp download produced no file".into())
    }
}

fn run(bin: &PathBuf, args: &[&str]) -> Result<String, String> {
    let qjs = bin_dir().join("qjs.exe");
    let mut cmd = std::process::Command::new(bin);
    if qjs.exists() {
        cmd.arg(format!(
            "--js-runtimes=quickjs:{}",
            qjs.to_str().ok_or("qjs path utf8")?
        ));
    }
    cmd.args(args);
    // CREATE_NO_WINDOW so no console flashes (0x08000000).
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("yt-dlp spawn: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "yt-dlp failed ({}): {}",
            out.status,
            trim(&stderr, 400)
        ));
    }
    Ok(stdout)
}

fn trim(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("{}...", &s[..max])
    }
}

/// Cache eviction: drop assembled/downloaded files older than 3 days at startup-ish calls.
pub fn prune_cache() {
    let Ok(entries) = std::fs::read_dir(data_dir().join("cache")) else {
        return;
    };
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata()
            && let Ok(modified) = meta.modified()
            && modified
                .elapsed()
                .map(|e| e > Duration::from_secs(3 * 86400))
                .unwrap_or(false)
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Unused-time hint so the compiler stays quiet about SystemTime until prune evolves.
#[allow(dead_code)]
fn _now() -> SystemTime {
    SystemTime::now()
}
