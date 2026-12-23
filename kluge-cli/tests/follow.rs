use kluge_cli::{follow_log, main_with, on_interrupt, LogFollow};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;

/// A recorded controller. The log route answers with the whole log, which
/// grows. The run is `running` for its first two status reads, then `last`.
fn serve_run(last: &'static str) -> (String, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let logs = Arc::new(AtomicUsize::new(0));
    let deletes = Arc::new(AtomicUsize::new(0));
    let logs_hit = logs.clone();
    let deleted = deletes.clone();
    let states = AtomicUsize::new(0);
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
            let (status, body) = if line.starts_with("POST /check ") {
                (200, "[]".to_string())
            } else if line.starts_with("POST /runs ") {
                (200, r#"{"name":"sample"}"#.to_string())
            } else if line.starts_with("GET /runs/sample/logs ") {
                let hit = logs_hit.fetch_add(1, Ordering::SeqCst);
                let body = match hit {
                    0 => "",
                    1 => "epoch 1\n",
                    _ => "epoch 1\nepoch 2\n",
                };
                (200, body.to_string())
            } else if line.starts_with("GET /runs ") {
                let hit = states.fetch_add(1, Ordering::SeqCst);
                let state = if hit < 3 { "running" } else { last };
                (200, format!(r#"[{{"name":"sample","state":"{state}","gpus":8,"age":1,"explain":""}}]"#))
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

fn serve() -> (String, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    serve_run("succeeded")
}

const SAMPLE: [&str; 10] = [
    "kluge", "run", "train.py", "on", "8", "h100", "for", "1h", "name", "sample",
];

/// `main_with` on another thread, so a stream that never ends is a failure
/// and not a hung test.
fn run_or_give_up(base: String) -> Option<(i32, String)> {
    let (send, receive) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let _ = send.send(main_with(&args(&SAMPLE), Some(&base)));
    });
    receive.recv_timeout(std::time::Duration::from_secs(5)).ok()
}

#[test]
fn the_stream_prints_each_line_once_and_ends_with_the_run() {
    let (base, _, deletes) = serve();
    let (code, out) = run_or_give_up(base).expect("the stream did not return in 5 s");
    assert_eq!(code, 0, "{out}");
    assert_eq!(out.matches("epoch 1\n").count(), 1, "{out}");
    assert_eq!(out.matches("epoch 2\n").count(), 1, "{out}");
    assert_eq!(deletes.load(Ordering::SeqCst), 0);
}

#[test]
fn the_stream_ends_on_a_failed_run_too() {
    let (base, _, _) = serve_run("failed");
    let (_, out) = run_or_give_up(base).expect("the stream did not return in 5 s");
    assert_eq!(out.matches("epoch 2\n").count(), 1, "{out}");
}

#[test]
fn a_stop_ends_the_stream_while_the_run_goes_on() {
    let (base, logs, deletes) = serve_run("running");
    let (send, receive) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut out = Vec::new();
        let reads = AtomicUsize::new(0);
        let stop = || reads.fetch_add(1, Ordering::SeqCst) >= 1;
        let code = kluge_cli::main_stream(
            &args(&SAMPLE),
            Some(&base),
            &mut kluge_cli::Stream {
                out: &mut out,
                stop: &stop,
                pause: std::time::Duration::ZERO,
            },
        );
        let _ = send.send((code, String::from_utf8(out).unwrap()));
    });
    let (code, out) = receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("a stop did not end the stream in 5 s");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("sample"), "{out}");
    assert_eq!(out.matches("epoch 1\n").count(), 1, "{out}");
    assert_eq!(logs.load(Ordering::SeqCst), 2, "two reads, then the stop");
    assert_eq!(deletes.load(Ordering::SeqCst), 0);
}

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

#[test]
fn run_prints_the_sentence_the_name_and_bytes_already_written() {
    let (base, logs, deletes) = serve();
    let (code, out) = run_or_give_up(base).expect("the stream did not return in 5 s");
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
