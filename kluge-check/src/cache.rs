use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileMeta {
    pub path: String,
    pub digest: String,
    pub size: u64,
    pub mode: String,
}

struct PartialChunk {
    buf: Vec<u8>,
    filled: Vec<bool>,
}

struct State {
    chunks: BTreeMap<String, Vec<u8>>,
    partial: BTreeMap<String, PartialChunk>,
    files: BTreeMap<String, FileMeta>,
}

pub fn chunk_digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The digest of a file, without holding it in memory.
pub fn file_digest(path: &std::path::Path) -> std::io::Result<String> {
    let mut digest = Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut digest)?;
    Ok(digest.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// A path as it goes in a request line.
pub fn encode_path(path: &str) -> String {
    let mut out = String::new();
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The path a request line named. None when it is not one.
pub fn decode_path(raw: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut bytes = raw.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let high = (bytes.next()? as char).to_digit(16)?;
        let low = (bytes.next()? as char).to_digit(16)?;
        out.push((high * 16 + low) as u8);
    }
    String::from_utf8(out).ok()
}

/// What the other end said when it refused.
pub(crate) fn refusal(status: u16, body: &[u8]) -> String {
    let body = String::from_utf8_lossy(body);
    format!("{status} {}", body.trim()).trim_end().to_string()
}

pub fn serve_chunks() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("chunk cache");
    let addr = listener.local_addr().expect("chunk cache");
    let state = Arc::new(Mutex::new(State {
        chunks: BTreeMap::new(),
        partial: BTreeMap::new(),
        files: BTreeMap::new(),
    }));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let Some((method, path, headers, body)) = read_http(&mut stream) else {
                continue;
            };
            let (status, response) = dispatch(&state, &method, &path, &headers, &body);
            let reason = match status {
                200 => "OK",
                400 => "Bad Request",
                404 => "Not Found",
                _ => "Error",
            };
            let head = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                response.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&response);
        }
    });
    format!("http://{addr}")
}

pub struct CacheClient {
    base: String,
}

impl CacheClient {
    pub fn new(base: &str) -> Self {
        Self {
            base: base.trim_end_matches('/').to_string(),
        }
    }

    pub fn put_chunk(&self, digest: &str, bytes: &[u8]) -> Result<(), String> {
        let (status, body) = exchange(&self.base, "PUT", &format!("/chunks/{digest}"), &[], bytes)?;
        if status == 200 {
            Ok(())
        } else {
            Err(refusal(status, &body))
        }
    }

    pub fn put_range(
        &self,
        digest: &str,
        start: u64,
        total: u64,
        bytes: &[u8],
    ) -> Result<(), String> {
        let end = start + bytes.len() as u64 - 1;
        let header = format!("Content-Range: bytes {start}-{end}/{total}");
        let (status, body) = exchange(
            &self.base,
            "PUT",
            &format!("/chunks/{digest}"),
            &[header],
            bytes,
        )?;
        if status == 200 {
            Ok(())
        } else {
            Err(refusal(status, &body))
        }
    }

    pub fn get_chunk(&self, digest: &str) -> Result<Vec<u8>, String> {
        let (status, body) = exchange(&self.base, "GET", &format!("/chunks/{digest}"), &[], b"")?;
        if status != 200 {
            return Err(refusal(status, &body));
        }
        if chunk_digest(&body) != digest {
            return Err(format!("chunk {digest} did not arrive whole"));
        }
        Ok(body)
    }

    pub fn put_file(&self, path: &str, digest: &str, size: u64, mode: &str) -> Result<(), String> {
        let body = serde_json::json!({ "digest": digest, "size": size, "mode": mode }).to_string();
        let (status, body) = exchange(
            &self.base,
            "PUT",
            &format!("/files/{}", encode_path(path)),
            &["Content-Type: application/json".to_string()],
            body.as_bytes(),
        )?;
        if status == 200 {
            Ok(())
        } else {
            Err(refusal(status, &body))
        }
    }

    pub fn list_files(&self, prefix: &str) -> Result<Vec<FileMeta>, String> {
        let raw = self.list_files_raw(prefix)?;
        serde_json::from_str(&raw).map_err(|err| err.to_string())
    }

    pub fn list_files_raw(&self, prefix: &str) -> Result<String, String> {
        let (status, body) = exchange(
            &self.base,
            "GET",
            &format!("/files?prefix={}", encode_path(prefix)),
            &[],
            b"",
        )?;
        if status == 200 {
            String::from_utf8(body).map_err(|err| err.to_string())
        } else {
            Err(refusal(status, &body))
        }
    }
}

fn dispatch(
    state: &Mutex<State>,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> (u16, Vec<u8>) {
    let Some(path) = decode_path(path) else { return (400, b"path".to_vec()) };
    let (route, query) = path.split_once('?').unwrap_or((path.as_str(), ""));
    if route.starts_with("/chunks/") {
        let digest = route["/chunks/".len()..].to_string();
        return match method {
            "PUT" => put_chunk(state, &digest, headers, body),
            "GET" => {
                let guard = state.lock().expect("chunks");
                match guard.chunks.get(&digest) {
                    Some(bytes) => (200, bytes.clone()),
                    None => (404, Vec::new()),
                }
            }
            _ => (404, Vec::new()),
        };
    }
    if route == "/files" && method == "GET" {
        let prefix = query
            .split('&')
            .find_map(|part| part.strip_prefix("prefix="))
            .unwrap_or("");
        let guard = state.lock().expect("chunks");
        let files: Vec<_> = guard
            .files
            .values()
            .filter(|file| file.path.starts_with(prefix))
            .cloned()
            .collect();
        let json = serde_json::to_vec(&files).unwrap_or_else(|_| b"[]".to_vec());
        return (200, json);
    }
    if method == "PUT" {
        if let Some(path) = route.strip_prefix("/files/") {
            let value: serde_json::Value = match serde_json::from_slice(body) {
                Ok(value) => value,
                Err(_) => return (400, b"file record".to_vec()),
            };
            let record = FileMeta {
                path: path.to_string(),
                digest: value["digest"].as_str().unwrap_or("").to_string(),
                size: value["size"].as_u64().unwrap_or(0),
                mode: value["mode"].as_str().unwrap_or("").to_string(),
            };
            state
                .lock()
                .expect("chunks")
                .files
                .insert(record.path.clone(), record);
            return (200, Vec::new());
        }
    }
    (404, Vec::new())
}

fn put_chunk(
    state: &Mutex<State>,
    digest: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> (u16, Vec<u8>) {
    let range = headers.iter().find_map(|(name, value)| {
        name.eq_ignore_ascii_case("content-range")
            .then_some(value.as_str())
    });
    let mut guard = state.lock().expect("chunks");
    let Some(range) = range else {
        if chunk_digest(body) != digest {
            return (400, b"digest".to_vec());
        }
        if let Some(existing) = guard.chunks.get(digest) {
            return if existing.as_slice() == body {
                (200, Vec::new())
            } else {
                (400, b"digest".to_vec())
            };
        }
        guard.chunks.insert(digest.to_string(), body.to_vec());
        return (200, Vec::new());
    };
    let Some((start, end, total)) = parse_range(range) else {
        return (400, b"range".to_vec());
    };
    if end < start || end - start + 1 != body.len() as u64 || total == 0 {
        return (400, b"range".to_vec());
    }
    {
        let partial = guard
            .partial
            .entry(digest.to_string())
            .or_insert_with(|| PartialChunk {
                buf: vec![0; total as usize],
                filled: vec![false; total as usize],
            });
        if partial.buf.len() != total as usize || end as usize >= partial.buf.len() {
            return (400, b"range".to_vec());
        }
        let from = start as usize;
        partial.buf[from..from + body.len()].copy_from_slice(body);
        for slot in &mut partial.filled[from..from + body.len()] {
            *slot = true;
        }
    }
    let finished = guard
        .partial
        .get(digest)
        .is_some_and(|partial| partial.filled.iter().all(|slot| *slot));
    if finished {
        let done = guard.partial.remove(digest).expect("partial").buf;
        if chunk_digest(&done) != digest {
            return (400, b"digest".to_vec());
        }
        guard.chunks.insert(digest.to_string(), done);
    }
    (200, Vec::new())
}

fn parse_range(value: &str) -> Option<(u64, u64, u64)> {
    let rest = value.trim().strip_prefix("bytes ")?;
    let (span, total) = rest.split_once('/')?;
    let (start, end) = span.split_once('-')?;
    Some((start.parse().ok()?, end.parse().ok()?, total.parse().ok()?))
}

fn exchange(
    base: &str,
    method: &str,
    path: &str,
    extra: &[String],
    body: &[u8],
) -> Result<(u16, Vec<u8>), String> {
    let (host, auth) = crate::endpoint(base);
    let mut stream = std::net::TcpStream::connect(host).map_err(|err| err.to_string())?;
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\n{auth}Content-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for header in extra {
        request.push_str(header);
        request.push_str("\r\n");
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .map_err(|err| err.to_string())?;
    stream.write_all(body).map_err(|err| err.to_string())?;
    let mut buf = Vec::new();
    stream
        .read_to_end(&mut buf)
        .map_err(|err| err.to_string())?;
    let split = buf
        .windows(4)
        .position(|mark| mark == b"\r\n\r\n")
        .ok_or("response")?;
    let head = String::from_utf8_lossy(&buf[..split]).to_string();
    let status = head
        .split_whitespace()
        .nth(1)
        .unwrap_or("0")
        .parse()
        .unwrap_or(0);
    Ok((status, buf[split + 4..].to_vec()))
}

fn read_http(
    stream: &mut std::net::TcpStream,
) -> Option<(String, String, Vec<(String, String)>, Vec<u8>)> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|mark| mark == b"\r\n\r\n") {
            break pos;
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut rest = buf[header_end + 4..].to_vec();
    let mut lines = head.split("\r\n");
    let request = lines.next()?;
    let mut parts = request.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut headers = Vec::new();
    let mut length = 0usize;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().unwrap_or(0);
        }
        headers.push((name.trim().to_string(), value.trim().to_string()));
    }
    while rest.len() < length {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        rest.extend_from_slice(&tmp[..n]);
    }
    rest.truncate(length);
    Some((method, path, headers, rest))
}
