use kluge_cli::main_with;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

fn serve(fetches: Arc<Mutex<Vec<String>>>, writes: Arc<AtomicUsize>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = match stream {
                Ok(stream) => stream,
                Err(_) => continue,
            };
            let mut buf = [0u8; 8192];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let line = req.lines().next().unwrap_or("");
            if line.starts_with("POST ") || line.starts_with("PUT ") || line.starts_with("DELETE ") {
                writes.fetch_add(1, Ordering::SeqCst);
            }
            let (status, body) = if line.starts_with("GET /runs/sample/outputs ") {
                (
                    200,
                    r#"[{"path":"results/a.pt","size":7,"digest":"aaa"},{"path":"results/b.pt","size":4,"digest":"bbb"}]"#
                        .to_string(),
                )
            } else if line.starts_with("GET /objects/") {
                let path = line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("")
                    .trim_start_matches("/objects/");
                fetches.lock().unwrap().push(path.to_string());
                let body = if path.ends_with("/a.pt") { "weights" } else { "other-object" };
                (200, body.to_string())
            } else {
                (404, String::new())
            };
            let response = format!(
                "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    format!("http://{addr}")
}

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

#[test]
fn outputs_lists_one_run_and_fetch_writes_one_object() {
    let fetches = Arc::new(Mutex::new(Vec::new()));
    let writes = Arc::new(AtomicUsize::new(0));
    let base = serve(fetches.clone(), writes.clone());
    let (code, out) = main_with(&args(&["kluge", "outputs", "sample"]), Some(&base));
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("results/a.pt") && out.contains("7") && out.contains("aaa"), "{out}");
    assert!(out.contains("results/b.pt") && out.contains("bbb"), "{out}");
    let dest = std::env::temp_dir().join(format!("kluge-fetch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::create_dir_all(&dest).unwrap();
    let local = dest.join("a.pt");
    let key = local.to_str().unwrap();
    let (code, out) = main_with(&args(&["kluge", "fetch", "sample", key]), Some(&base));
    assert_eq!(code, 0, "{out}");
    assert_eq!(std::fs::read(&local).unwrap(), b"weights");
    let seen = fetches.lock().unwrap().clone();
    assert_eq!(seen, [key]);
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    let (code, out) = main_with(&args(&["kluge", "out", "sample"]), Some(&base));
    assert_ne!(code, 0, "{out}");
    let _ = std::fs::remove_dir_all(dest);
}

/// E19-T9: an object is bytes, not text.
#[test]
fn fetch_writes_a_binary_object_whole() {
    let base = kluge_check::serve_objects();
    let bytes: Vec<u8> = (0..=255u8).cycle().take(5000).collect();
    let dest = std::env::temp_dir().join(format!("kluge fetch bin {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::create_dir_all(&dest).unwrap();
    let path = dest.join("model 1.pt").display().to_string();
    kluge_check::ObjectClient::new(&base).put_object(&path, &bytes).unwrap();
    let (code, out) = main_with(&args(&["kluge", "fetch", "sample", &path]), Some(&base));
    assert_eq!(code, 0, "{out}");
    assert!(std::fs::read(&path).unwrap() == bytes, "the bytes differ");
    let _ = std::fs::remove_dir_all(dest);
}
