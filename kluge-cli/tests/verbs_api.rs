use kluge_cli::main_with;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;

fn serve() -> (String, Arc<AtomicUsize>) {
    let posts = Arc::new(AtomicUsize::new(0));
    let seen = posts.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = match stream {
                Ok(stream) => stream,
                Err(_) => continue,
            };
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let line = req.lines().next().unwrap_or("");
            if line.starts_with("POST ") {
                seen.fetch_add(1, Ordering::SeqCst);
            }
            let body = if line.starts_with("GET /runs/ablation/explain ") {
                r#"{"code":"pool.waiting","severity":"note","message":"waiting for a machine","span":{"file":"ablation","line":1,"column":1,"text":"ablation"},"notes":[],"suggestions":[]}"#.to_string()
            } else if line.starts_with("GET /runs/ablation/attach ") {
                "pod/ablation".to_string()
            } else {
                String::new()
            };
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (format!("http://{addr}"), posts)
}

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

#[test]
fn explain_debug_and_attach_use_the_api() {
    let (base, posts) = serve();
    let (code, out) = main_with(&args(&["kluge", "explain", "ablation"]), Some(&base));
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("waiting for a machine"), "{out}");
    assert!(out.contains("pool.waiting"), "{out}");

    let (code, out) = main_with(
        &args(&["kluge", "debug", "train.py", "on", "8", "h100"]),
        Some(&base),
    );
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("on h100"), "{out}");
    assert!(out.contains("across 1"), "{out}");
    assert_eq!(posts.load(Ordering::SeqCst), 0, "debug does not submit");

    let (code, out) = main_with(&args(&["kluge", "attach", "ablation"]), Some(&base));
    assert_eq!(code, 0, "{out}");
    assert_eq!(out.trim(), "pod/ablation");
}

#[test]
fn without_an_address_they_need_a_cluster() {
    for verb in ["explain", "debug", "attach"] {
        let (code, out) = main_with(&args(&["kluge", verb, "ablation"]), None);
        assert_ne!(code, 0, "{verb}");
        assert!(out.contains("needs a cluster"), "{verb} {out}");
    }
}
