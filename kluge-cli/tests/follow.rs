use kluge_cli::{follow_log, main_with, on_interrupt, LogFollow};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;

fn serve() -> (String, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let logs = Arc::new(AtomicUsize::new(0));
    let deletes = Arc::new(AtomicUsize::new(0));
    let logs_hit = logs.clone();
    let deleted = deletes.clone();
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
            let (status, body) = if line.starts_with("POST /runs ") {
                (200, r#"{"name":"sample"}"#.to_string())
            } else if line.starts_with("GET /runs/sample/logs ") {
                let hit = logs_hit.fetch_add(1, Ordering::SeqCst);
                let body = match hit {
                    0 => "epoch 1",
                    1 => "epoch 2",
                    _ => "",
                };
                (200, body.to_string())
            } else if line.starts_with("DELETE ") {
                deleted.fetch_add(1, Ordering::SeqCst);
                (200, "sample".to_string())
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
    (format!("http://{addr}"), logs, deletes)
}

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

#[test]
fn run_prints_the_sentence_the_name_and_bytes_already_written() {
    let (base, logs, deletes) = serve();
    let (code, out) = main_with(
        &args(&[
            "kluge", "run", "train.py", "on", "8", "h100", "for", "1h", "name", "sample",
        ]),
        Some(&base),
    );
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("train.py"), "{out}");
    assert!(out.contains("sample"), "{out}");
    assert!(out.contains("epoch 1"), "{out}");
    assert!(out.contains("epoch 2"), "{out}");
    assert!(logs.load(Ordering::SeqCst) >= 2, "the follow reads the next chunk");
    assert_eq!(deletes.load(Ordering::SeqCst), 0);
}

#[test]
fn interrupt_stops_before_the_next_chunk() {
    let mut follow = LogFollow {
        stop: false,
        cancelled: false,
    };
    let mut reads = 0;
    let out = follow_log(
        &mut |follow| {
            reads += 1;
            if reads == 1 {
                on_interrupt(follow);
                return Some("epoch 1".to_string());
            }
            Some("epoch 2".to_string())
        },
        &mut follow,
    );
    assert_eq!(out, "epoch 1");
    assert!(follow.stop);
    assert!(!follow.cancelled);
    assert_eq!(reads, 1);
}
