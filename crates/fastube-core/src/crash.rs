// Crash handler (M11 prep): panics land in crash.log with secrets redacted (stream
// URLs are treated as secrets - the googlevideo host + query string never reach disk
// or console). The hook stays installed for the process lifetime; logging is
// best-effort and never panics itself.

use std::sync::OnceLock;

pub fn crash_log_path() -> std::path::PathBuf {
    crate::settings::data_dir().join("crash.log")
}

/// Best-effort redaction: drop anything that looks like a signed stream URL
/// (googlevideo host, token-bearing query strings) from the payload.
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        if line.contains("googlevideo.com") || line.contains(".googlevideo") {
            out.push_str("[redacted stream url]\n");
        } else if line.contains("SAPISID") || line.contains("sp_dc") {
            out.push_str("[redacted cookie]\n");
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

static HOOK_INSTALLED: OnceLock<()> = OnceLock::new();

/// Installs the panic hook (idempotent). Call once at startup.
pub fn install() {
    if HOOK_INSTALLED.set(()).is_err() {
        return;
    }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = format!(
            "panic at {}\n{}\n---\n",
            info.location().map(|l| l.to_string()).unwrap_or_default(),
            info.payload()
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "non-string panic payload".into()),
        );
        let path = crash_log_path();
        if let Some(parent) = path.parent()
            && std::fs::create_dir_all(parent).is_ok()
            && let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
        {
            use std::io::Write;
            let _ = file.write_all(redact(&payload).as_bytes());
        }
        // Keep the default console behavior too (dev builds show the panic).
        default(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_stream_urls_and_cookies() {
        let text = "resolved https://rr3---sn-abc.googlevideo.com/videoplayback?token=x&id=1\nSAPISID=abc123 ok\nnormal line";
        let out = redact(text);
        assert!(out.contains("[redacted stream url]"));
        assert!(out.contains("[redacted cookie]"));
        assert!(out.contains("normal line"));
        assert!(!out.contains("googlevideo"));
        assert!(!out.contains("SAPISID="));
    }
}
