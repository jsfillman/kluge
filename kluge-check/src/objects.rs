use crate::chunk_digest;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ObjectMeta {
    pub key: String,
    pub size: u64,
    pub digest: String,
}

struct State {
    objects: BTreeMap<String, Vec<u8>>,
}

pub fn serve_objects() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("object store");
    let addr = listener.local_addr().expect("object store");
    let state = Arc::new(Mutex::new(State {
        objects: BTreeMap::new(),
    }));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let Some((method, path, body)) = read_http(&mut stream) else {
                continue;
            };
            let (status, headers, response) = dispatch(&state, &method, &path, &body);
            let mut head = format!("HTTP/1.1 {status} OK\r\n");
            for header in headers {
                head.push_str(&header);
                head.push_str("\r\n");
            }
            head.push_str(&format!(
                "Content-Length: {}\r\nConnection: close\r\n\r\n",
                response.len()
            ));
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&response);
        }
    });
    format!("http://{addr}")
}

pub struct ObjectClient {
    base: String,
}

impl ObjectClient {
    pub fn new(base: &str) -> Self {
        Self {
            base: base.trim_end_matches('/').to_string(),
        }
    }

    pub fn put_object(&self, key: &str, bytes: &[u8]) -> Result<(), String> {
        let (status, _, _) = exchange_body(&self.base, "PUT", &format!("/objects/{key}"), bytes)?;
        if status == 200 {
            Ok(())
        } else {
            Err(format!("{status}"))
        }
    }

    pub fn get_object(&self, key: &str) -> Result<Vec<u8>, String> {
        let (status, _, body) = exchange(&self.base, "GET", &format!("/objects/{key}"), b"")?;
        if status == 200 {
            Ok(body)
        } else {
            Err(format!("{status}"))
        }
    }

    pub fn head_object(&self, key: &str) -> Result<(u64, String), String> {
        let (status, headers, _) = exchange(&self.base, "HEAD", &format!("/objects/{key}"), b"")?;
        if status != 200 {
            return Err(format!("{status}"));
        }
        let size = header(&headers, "x-kluge-size")
            .ok_or("size")?
            .parse()
            .map_err(|_| "size".to_string())?;
        let digest = header(&headers, "x-kluge-digest").ok_or("digest")?;
        Ok((size, digest))
    }

    pub fn list_objects(&self, prefix: &str) -> Result<Vec<ObjectMeta>, String> {
        let raw = self.list_objects_raw(prefix)?;
        serde_json::from_str(&raw).map_err(|err| err.to_string())
    }

    pub fn list_objects_raw(&self, prefix: &str) -> Result<String, String> {
        let (status, _, body) =
            exchange(&self.base, "GET", &format!("/objects?prefix={prefix}"), b"")?;
        if status == 200 {
            String::from_utf8(body).map_err(|err| err.to_string())
        } else {
            Err(format!("{status}"))
        }
    }
}

fn header(headers: &[(String, String)], name: &str) -> Option<String> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
}

fn dispatch(
    state: &Mutex<State>,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, Vec<String>, Vec<u8>) {
    let (route, query) = path.split_once('?').unwrap_or((path, ""));
    if route == "/objects" && method == "GET" {
        let prefix = query
            .split('&')
            .find_map(|part| part.strip_prefix("prefix="))
            .unwrap_or("");
        let guard = state.lock().expect("objects");
        let listed: Vec<ObjectMeta> = guard
            .objects
            .iter()
            .filter(|(key, _)| key.starts_with(prefix))
            .map(|(key, bytes)| ObjectMeta {
                key: key.clone(),
                size: bytes.len() as u64,
                digest: chunk_digest(bytes),
            })
            .collect();
        let json = serde_json::to_vec(&listed).unwrap_or_else(|_| b"[]".to_vec());
        return (200, Vec::new(), json);
    }
    let Some(key) = route.strip_prefix("/objects/") else {
        return (404, Vec::new(), Vec::new());
    };
    let mut guard = state.lock().expect("objects");
    match method {
        "PUT" => {
            guard.objects.insert(key.to_string(), body.to_vec());
            (200, Vec::new(), Vec::new())
        }
        "GET" => match guard.objects.get(key) {
            Some(bytes) => (200, Vec::new(), bytes.clone()),
            None => (404, Vec::new(), Vec::new()),
        },
        "HEAD" => match guard.objects.get(key) {
            Some(bytes) => (
                200,
                vec![
                    format!("X-Kluge-Size: {}", bytes.len()),
                    format!("X-Kluge-Digest: {}", chunk_digest(bytes)),
                ],
                Vec::new(),
            ),
            None => (404, Vec::new(), Vec::new()),
        },
        _ => (404, Vec::new(), Vec::new()),
    }
}

fn exchange(
    base: &str,
    method: &str,
    path: &str,
    body: &[u8],
) -> Result<(u16, Vec<(String, String)>, Vec<u8>), String> {
    exchange_body(base, method, path, body)
}

fn exchange_body(
    base: &str,
    method: &str,
    path: &str,
    body: &[u8],
) -> Result<(u16, Vec<(String, String)>, Vec<u8>), String> {
    let host = base.trim_start_matches("http://");
    let mut stream = std::net::TcpStream::connect(host).map_err(|err| err.to_string())?;
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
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
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap_or("")
        .split_whitespace()
        .nth(1)
        .unwrap_or("0")
        .parse()
        .unwrap_or(0);
    let mut headers = Vec::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_string(), value.trim().to_string()));
        }
    }
    Ok((status, headers, buf[split + 4..].to_vec()))
}

fn read_http(stream: &mut std::net::TcpStream) -> Option<(String, String, Vec<u8>)> {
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
    let mut length = 0usize;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    while rest.len() < length {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        rest.extend_from_slice(&tmp[..n]);
    }
    rest.truncate(length);
    Some((method, path, rest))
}
