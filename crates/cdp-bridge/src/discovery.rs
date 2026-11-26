//! Sync TCP auto-discovery for Electron CDP debugging ports (`9222..=9230`).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

use serde::Deserialize;

/// Start of the default Electron remote-debugging port range.
pub const DEFAULT_PORT_START: u16 = 9222;
/// End of the default Electron remote-debugging port range (inclusive).
pub const DEFAULT_PORT_END: u16 = 9230;

const CONNECT_TIMEOUT: Duration = Duration::from_millis(10);
const IO_TIMEOUT: Duration = Duration::from_millis(40);

/// Metadata for a Chromium/Electron debuggable target returned by `/json`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CdpTarget {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default)]
    pub target_type: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(rename = "webSocketDebuggerUrl", default)]
    pub web_socket_debugger_url: Option<String>,
}

/// Scans `port_start..=port_end` on `127.0.0.1` and collects eligible `page` targets in parallel.
#[must_use]
pub fn discover_targets(port_start: u16, port_end: u16) -> Vec<CdpTarget> {
    if port_start > port_end {
        return Vec::new();
    }
    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity((port_end - port_start + 1) as usize);
        for port in port_start..=port_end {
            handles.push(s.spawn(move || query_port_targets(port)));
        }
        let mut results = Vec::new();
        for h in handles {
            if let Ok(Some(mut targets)) = h.join() {
                results.append(&mut targets);
            }
        }
        results
    })
}

/// Finds the first unbound localhost TCP port in `port_start..=port_end`.
#[must_use]
pub fn find_first_free_port(port_start: u16, port_end: u16) -> Option<u16> {
    (port_start..=port_end).find(|&port| TcpListener::bind(("127.0.0.1", port)).is_ok())
}

fn query_port_targets(port: u16) -> Option<Vec<CdpTarget>> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).ok()?;
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));

    let req = format!(
        "GET /json HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).ok()?;

    let mut raw = Vec::with_capacity(4096);
    let _ = stream.read_to_end(&mut raw);
    if raw.is_empty() {
        return None;
    }

    let body = extract_http_body(&raw)?;
    let parsed: Vec<CdpTarget> = serde_json::from_slice(&body).ok()?;

    // Strictly connect only to main "page" targets; ignore workers, background pages, iframes, devtools, etc.
    let filtered = parsed
        .into_iter()
        .filter(|t| {
            t.target_type.eq_ignore_ascii_case("page")
                && t.web_socket_debugger_url
                    .as_deref()
                    .is_some_and(|u| !u.is_empty())
                && !t.url.starts_with("devtools://")
                && !t.url.starts_with("chrome-devtools://")
                && !t.url.starts_with("data:")
                && !t.url.starts_with("chrome-extension://")
        })
        .collect();

    Some(filtered)
}

fn extract_http_body(raw: &[u8]) -> Option<Vec<u8>> {
    let header_end = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let headers = String::from_utf8_lossy(&raw[..header_end]).to_ascii_lowercase();
    let body = &raw[header_end + 4..];

    if headers.contains("transfer-encoding: chunked") {
        decode_chunked_body(body)
    } else {
        Some(body.to_vec())
    }
}

fn decode_chunked_body(mut data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let crlf = data.windows(2).position(|w| w == b"\r\n")?;
        let size_line = std::str::from_utf8(&data[..crlf]).ok()?;
        let hex_part = size_line.split(';').next()?.trim();
        let size = usize::from_str_radix(hex_part, 16).ok()?;
        data = &data[crlf + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size {
            return None;
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    Some(out)
}
