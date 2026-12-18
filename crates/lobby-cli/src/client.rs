//! Blocking HTTP client for the CLI (the Python used urllib). `ureq` gives TLS + timeouts.

use serde_json::Value as Json;
use std::time::Duration;

fn agent(timeout: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(timeout))
        .build()
}

/// Returns (status, body). Status 0 = the lobby could not be reached (connection error).
pub fn req(
    base: &str,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&Json>,
    timeout: u64,
) -> (u16, Option<Json>) {
    let url = format!("{}{}", base.trim_end_matches('/'), path);
    let ag = agent(timeout);
    let mut r = ag.request(method, &url);
    if let Some(t) = token {
        r = r.set("X-Lobby-Token", t);
    }
    let res = match body {
        Some(b) => r
            .set("Content-Type", "application/json")
            .send_json(b.clone()),
        None => r.call(),
    };
    match res {
        Ok(resp) => {
            let status = resp.status();
            let text = resp.into_string().unwrap_or_default();
            let parsed = if text.trim().is_empty() {
                None
            } else {
                serde_json::from_str::<Json>(&text).ok()
            };
            (status, parsed)
        }
        Err(ureq::Error::Status(code, resp)) => {
            let text = resp.into_string().unwrap_or_default();
            let parsed = serde_json::from_str::<Json>(&text).unwrap_or_else(
                |_| serde_json::json!({"error": text.chars().take(500).collect::<String>()}),
            );
            (code, Some(parsed))
        }
        Err(e) => (
            0,
            Some(serde_json::json!({"error": format!("cannot reach lobby: {e}")})),
        ),
    }
}

pub fn download(base: &str, path: &str, timeout: u64) -> Result<Vec<u8>, String> {
    let url = format!("{}{}", base.trim_end_matches('/'), path);
    let ag = agent(timeout);
    let resp = ag.get(&url).call().map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    use std::io::Read;
    resp.into_reader()
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

pub fn err_text(r: &Option<Json>) -> String {
    r.as_ref()
        .and_then(|v| v.get("error"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}
