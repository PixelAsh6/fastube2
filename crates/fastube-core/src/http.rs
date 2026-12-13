// Blocking HTTP helpers over the shared ureq agent (rustls). The engine's resolve threads
// and image fetches all go through one agent so the UA and IP behavior stay consistent
// (YouTube 403 avoidance, per the PO-Token-Guide FAQ).

use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;

pub const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:132.0) Gecko/20100101 Firefox/132.0";

pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .user_agent(USER_AGENT)
            .timeout_connect(Duration::from_secs(10))
            .timeout(Duration::from_secs(120))
            .build()
    })
}

pub fn get_text(url: &str) -> Option<String> {
    agent().get(url).call().ok()?.into_string().ok()
}

pub fn get_bytes(url: &str) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    agent()
        .get(url)
        .call()
        .ok()?
        .into_reader()
        .read_to_end(&mut buf)
        .ok()?;
    Some(buf)
}

/// Range request for probing/resuming; returns status + the byte body (small probes only).
pub fn get_range(url: &str, start: u64, len: u64) -> Result<Vec<u8>, String> {
    let resp = agent()
        .get(url)
        .set("Range", &format!("bytes={start}-{}", start + len - 1))
        .call()
        .map_err(|e| format!("range get: {e}"))?;
    let mut buf = Vec::new();
    resp.into_reader()
        .take(len)
        .read_to_end(&mut buf)
        .map_err(|e| format!("range read: {e}"))?;
    Ok(buf)
}

pub fn post_json(url: &str, body: &serde_json::Value) -> Result<serde_json::Value, String> {
    post_json_auth(url, body, &[])
}

/// post_json with extra request headers (Cookie / Authorization for signed-in requests).
pub fn post_json_auth(
    url: &str,
    body: &serde_json::Value,
    headers: &[(&str, &str)],
) -> Result<serde_json::Value, String> {
    let mut req = agent().post(url).set("Content-Type", "application/json");
    for (name, value) in headers {
        req = req.set(name, value);
    }
    let resp = req
        .send_json(body.clone())
        .map_err(|e| format!("post {url}: {e}"))?;
    resp.into_json::<serde_json::Value>()
        .map_err(|e| format!("json decode {url}: {e}"))
}
