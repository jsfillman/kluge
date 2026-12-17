//! E26-T2: `kluge menu` builds its screen from the live API.
use kluge_cli::main_with;
use std::io::{Read, Write};
use std::net::TcpListener;

/// A recorded controller with a pool of two machines of four `sim`.
fn serve(runs: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let line = req.lines().next().unwrap_or("");
            let (status, body) = if line.starts_with("GET /runs ") {
                (200, runs)
            } else if line.starts_with("GET /pool ") {
                (200, r#"[{"kind":"sim","gpus":4,"count":2}]"#)
            } else {
                (404, "")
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

const TWO: &str = r#"[
{"name":"train","state":"running","gpus":4,"age":600,"explain":"","across":1,"for":3600},
{"name":"big","state":"pending","gpus":8,"age":120,"explain":"8 more needed","across":2,"for":7200},
{"name":"old","state":"succeeded","gpus":1,"age":9000,"explain":"","across":1,"for":600}
]"#;

const ONE: &str = r#"[{"name":"big","state":"pending","gpus":8,"age":120,"explain":"8 more needed","across":2,"for":7200}]"#;

#[test]
fn the_menu_lists_the_runs_of_the_api() {
    let base = serve(TWO);
    let (code, out) = main_with(&args(&["kluge", "menu"]), Some(&base));
    assert_eq!(code, 0, "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "kluge 3", "{out}");
    assert_eq!(lines[1], "  train running 4 600", "{out}");
    assert_eq!(lines[2], "  big pending 8 120", "{out}");
    assert_eq!(lines.len(), 4, "{out}");
}

#[test]
fn one_run_starts_selected_and_shows_its_explain_line() {
    let base = serve(ONE);
    let (code, out) = main_with(&args(&["kluge", "menu"]), Some(&base));
    assert_eq!(code, 0, "{out}");
    assert_eq!(out, "kluge 1\n* big pending 8 120\n  8 more needed", "{out}");
}

#[test]
fn no_address_is_kluge_zero() {
    let (code, out) = main_with(&args(&["kluge", "menu"]), None);
    assert_eq!(code, 0, "{out}");
    assert_eq!(out, "kluge 0");
}
