//! E25-T1: the binary reads its flags on both paths, and finds the address file.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::{Arc, Mutex};

fn home(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("kluge-flags-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn kluge(home: &std::path::Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_kluge"))
        .args(args)
        .env_remove("KLUGE_API")
        .env("HOME", home)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
    )
}

/// A recorded controller. It keeps each request line with its body, and
/// answers `/check` with `checks`.
fn serve(checks: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = seen.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut buf = [0u8; 16384];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let line = req.lines().next().unwrap_or("").to_string();
            let body = req.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
            record.lock().unwrap().push(format!("{line}\n{body}"));
            let (status, answer) = if line.starts_with("POST /check ") {
                (200, checks.to_string())
            } else if line.starts_with("POST /runs ") {
                (200, r#"{"name":"sample"}"#.to_string())
            } else if line.starts_with("GET /runs ") {
                (200, r#"[{"name":"sample","state":"succeeded"}]"#.to_string())
            } else {
                (200, String::new())
            };
            let response = format!(
                "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (addr.to_string(), seen)
}

fn with_address(tag: &str, addr: &str) -> std::path::PathBuf {
    let dir = home(tag);
    std::fs::create_dir_all(dir.join(".kluge")).unwrap();
    std::fs::write(dir.join(".kluge/api"), format!("{addr}\n")).unwrap();
    dir
}

const WARNING: &str = r#"[{"code":"image.denied","severity":"warning","message":"floating tag","span":{"file":"","line":1,"column":1,"text":"latest","label":null},"notes":[],"suggestions":[]}]"#;

#[test]
fn a_leading_flag_is_read_with_no_address() {
    let (code, out) = kluge(&home("lead"), &["run", "--dry-run", "train.py", "on", "1", "h100", "for", "1h"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("run train.py"), "{out}");
    assert!(!out.contains("parse.unknown"), "{out}");
}

#[test]
fn a_trailing_flag_is_read_with_no_address() {
    let (code, out) = kluge(&home("trail"), &["run", "train.py", "on", "1", "h100", "for", "1h", "--dry-run"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("for 1 hour"), "{out}");
    assert!(!out.contains("--dry-run"), "{out}");
}

#[test]
fn json_prints_the_spec_as_data() {
    let (code, out) = kluge(&home("json"), &["run", "train.py", "on", "1", "h100", "for", "1h", "--json"]);
    assert_eq!(code, 0, "{out}");
    let value: serde_json::Value = serde_json::from_str(out.trim()).expect(&out);
    assert_eq!(value["spec"]["run"][0], "train.py", "{out}");
    assert!(value["diagnostics"].as_array().unwrap().is_empty(), "{out}");
    assert!(value.get("name").is_none(), "{out}");
}

#[test]
fn the_address_file_names_the_cluster() {
    let (addr, seen) = serve("[]");
    let dir = with_address("file", &addr);
    let (code, out) = kluge(&dir, &["run", "train.py", "on", "1", "h100", "for", "1h", "name", "sample"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("sample"), "{out}");
    let seen = seen.lock().unwrap();
    assert!(seen.iter().any(|req| req.starts_with("POST /runs ")), "{seen:?}");
}

#[test]
fn a_dry_run_checks_the_spec_and_does_not_submit() {
    let (addr, seen) = serve("[]");
    let dir = with_address("dry", &addr);
    let (code, out) = kluge(&dir, &["run", "--dry-run", "train.py", "on", "1", "h100", "for", "1h"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("run train.py"), "{out}");
    let seen = seen.lock().unwrap();
    let check = seen.iter().find(|req| req.starts_with("POST /check ")).expect("no check");
    let body: serde_json::Value = serde_json::from_str(check.split_once('\n').unwrap().1).expect(check);
    assert_eq!(body["run"][0], "train.py", "{check}");
    assert!(body.get("text").is_none(), "{check}");
    assert!(!seen.iter().any(|req| req.starts_with("POST /runs ")), "{seen:?}");
}

#[test]
fn strict_refuses_a_warning_from_the_cluster() {
    let (addr, seen) = serve(WARNING);
    let dir = with_address("strict", &addr);
    let (code, out) = kluge(&dir, &["run", "train.py", "on", "1", "h100", "for", "1h", "--strict"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("image.denied"), "{out}");
    assert!(!seen.lock().unwrap().iter().any(|req| req.starts_with("POST /runs ")));
}

#[test]
fn json_with_an_address_names_the_run_and_returns() {
    let (addr, _) = serve("[]");
    let dir = with_address("jsonapi", &addr);
    let (code, out) = kluge(&dir, &["run", "train.py", "on", "1", "h100", "for", "1h", "name", "sample", "--json"]);
    assert_eq!(code, 0, "{out}");
    let value: serde_json::Value = serde_json::from_str(out.trim()).expect(&out);
    assert_eq!(value["name"], "sample", "{out}");
    assert_eq!(value["spec"]["run"][0], "train.py", "{out}");
}
