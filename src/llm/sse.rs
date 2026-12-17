//! Minimal readers for Server-Sent Events and newline-delimited JSON streams.

use anyhow::Result;
use futures::StreamExt;

/// Calls `on_line` for each complete line of the body. Return `Ok(false)` to stop.
pub async fn for_each_line(
    resp: reqwest::Response,
    mut on_line: impl FnMut(&str) -> Result<bool>,
) -> Result<()> {
    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = stream.next().await {
        buf.extend_from_slice(&chunk?);
        while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let raw: Vec<u8> = buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&raw);
            if !on_line(line.trim_end_matches(['\n', '\r']))? {
                return Ok(());
            }
        }
    }
    if !buf.is_empty() {
        let line = String::from_utf8_lossy(&buf).to_string();
        on_line(line.trim_end_matches(['\n', '\r']))?;
    }
    Ok(())
}

/// Calls `on_event(event_name, data)` for each SSE event. Return `Ok(false)` to stop.
pub async fn for_each_event(
    resp: reqwest::Response,
    mut on_event: impl FnMut(Option<&str>, &str) -> Result<bool>,
) -> Result<()> {
    let mut event: Option<String> = None;
    let mut data = String::new();
    let mut stopped = false;
    for_each_line(resp, |line| {
        if line.is_empty() {
            if !data.is_empty() {
                let keep = on_event(event.as_deref(), &data)?;
                data.clear();
                event = None;
                if !keep {
                    stopped = true;
                    return Ok(false);
                }
            }
            event = None;
            return Ok(true);
        }
        if let Some(v) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(v.strip_prefix(' ').unwrap_or(v));
        } else if let Some(v) = line.strip_prefix("event:") {
            event = Some(v.trim().to_string());
        }
        Ok(true)
    })
    .await?;
    if !stopped && !data.is_empty() {
        on_event(event.as_deref(), &data)?;
    }
    Ok(())
}
